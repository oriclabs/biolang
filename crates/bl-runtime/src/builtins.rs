use bl_core::bio_core::number_order::NumberOrder;
use bl_core::error::{BioLangError, ErrorKind, Result};
#[cfg(feature = "native")]
use bl_core::new_file::NewFile;
use bl_core::value::RecordMap;
use bl_core::value::{Arity, GenomicInterval, Strand, StreamValue, Table, Value};

use crate::env::Environment;

use std::io::Write;
use std::sync::{Arc, Mutex};

thread_local! {
    static OUTPUT_BUFFER: std::cell::RefCell<Option<Arc<Mutex<String>>>> =
        const { std::cell::RefCell::new(None) };
    /// The output sink, if any, forwards to the process's stdout.
    static SINK_IS_STDOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static OUTPUT_SINK: std::cell::RefCell<Option<Arc<dyn Fn(&str) + Send + Sync>>> =
        std::cell::RefCell::new(None);
    static DISPLAY_SINK: std::cell::RefCell<Option<Arc<dyn Fn(&Value, Option<usize>) + Send + Sync>>> =
        std::cell::RefCell::new(None);
    /// Byte offset of the statement currently executing, for attributing
    /// printed values back to the line that produced them.
    static CURRENT_OFFSET: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    /// True when the last write_output call did not end with a newline.
    static NEEDS_NEWLINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static RUN_PARAMETERS: std::cell::RefCell<RecordMap> =
        std::cell::RefCell::new(RecordMap::new());
}

/// Install typed parameters supplied by the host (`bl run --param NAME=VALUE`).
pub fn set_run_parameters(parameters: RecordMap) {
    RUN_PARAMETERS.with(|cell| *cell.borrow_mut() = parameters);
}

/// Clear host-supplied run parameters after an execution finishes.
pub fn clear_run_parameters() {
    RUN_PARAMETERS.with(|cell| cell.borrow_mut().clear());
}

/// Set a thread-local output capture buffer. When set, print/println write here instead of stdout.
pub fn set_output_buffer(buf: Option<Arc<Mutex<String>>>) {
    OUTPUT_BUFFER.with(|cell| *cell.borrow_mut() = buf);
}

/// Where this thread's printed output and displayed values go.
#[derive(Clone)]
pub(crate) struct OutputTargets {
    buffer: Option<Arc<Mutex<String>>>,
    sink: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    display: Option<Arc<dyn Fn(&Value, Option<usize>) + Send + Sync>>,
}

/// The calling thread's output targets, to install on a thread it starts.
pub(crate) fn capture_output() -> OutputTargets {
    OutputTargets {
        buffer: OUTPUT_BUFFER.with(|cell| cell.borrow().clone()),
        sink: OUTPUT_SINK.with(|cell| cell.borrow().clone()),
        display: DISPLAY_SINK.with(|cell| cell.borrow().clone()),
    }
}

/// Send this thread's output where `targets` says.
pub(crate) fn install_output(targets: OutputTargets) {
    OUTPUT_BUFFER.with(|cell| *cell.borrow_mut() = targets.buffer);
    OUTPUT_SINK.with(|cell| *cell.borrow_mut() = targets.sink);
    DISPLAY_SINK.with(|cell| *cell.borrow_mut() = targets.display);
}

/// Set a live thread-local output sink. The sink takes precedence over buffered
/// capture and is used by structured CLI integrations to stream print output.
/// Say whether the output sink just forwards to stdout, as the CLI's does.
/// A table printed through such a sink to a terminal can then be styled.
pub fn set_output_sink_is_stdout(is_stdout: bool) {
    SINK_IS_STDOUT.with(|cell| cell.set(is_stdout));
}

pub fn set_output_sink(sink: Option<Arc<dyn Fn(&str) + Send + Sync>>) {
    OUTPUT_SINK.with(|cell| *cell.borrow_mut() = sink);
}

/// Set a thread-local observer notified with every value handed to `print` or
/// `println`.
///
/// Structured front ends previously derived typed results from the program's
/// final value alone, so `println(table)` — the spelling every example and
/// every book chapter uses — produced ASCII in the log and nothing else. A
/// displayed value is exactly the value the author wanted to look at, so it is
/// the right thing to promote to a typed result.
/// The sink also receives the byte offset of the statement that produced the
/// value, so front ends can show a result beside the line that printed it.
pub fn set_display_sink(sink: Option<Arc<dyn Fn(&Value, Option<usize>) + Send + Sync>>) {
    DISPLAY_SINK.with(|cell| *cell.borrow_mut() = sink);
}

/// Record which statement is executing.
///
/// Set by the interpreter as it walks statements. It is a plain `Cell` write on
/// a hot path, so it stays a single machine word and does nothing at all when
/// no front end has installed a display sink.
pub fn set_current_offset(offset: Option<usize>) {
    CURRENT_OFFSET.with(|cell| cell.set(offset));
}

/// Byte offset of the statement currently executing, if the interpreter set one.
pub fn current_offset() -> Option<usize> {
    CURRENT_OFFSET.with(|cell| cell.get())
}

fn observe_display(values: &[Value]) {
    let sink = DISPLAY_SINK.with(|cell| cell.borrow().clone());
    if let Some(sink) = sink {
        let offset = current_offset();
        for value in values {
            sink(value, offset);
        }
    }
}

pub(crate) fn write_output(text: &str) {
    let handled = OUTPUT_SINK.with(|cell| {
        let sink = cell.borrow().clone();
        if let Some(sink) = sink {
            sink(text);
            true
        } else {
            false
        }
    });
    if !handled {
        OUTPUT_BUFFER.with(|cell| {
            let borrow = cell.borrow();
            if let Some(ref buf) = *borrow {
                if let Ok(mut s) = buf.lock() {
                    s.push_str(text);
                }
            } else {
                print!("{text}");
                let _ = std::io::stdout().flush();
            }
        });
    }
    NEEDS_NEWLINE.with(|flag| flag.set(!text.ends_with('\n')));
}

/// If the last `print()` call left the cursor mid-line, emit a newline.
/// Call this after interpreting a statement in the REPL.
pub fn flush_trailing_newline() {
    NEEDS_NEWLINE.with(|flag| {
        if flag.get() {
            write_output("\n");
            flag.set(false);
        }
    });
}

/// Register all built-in functions into the environment.
pub fn register_builtins(env: &mut Environment) {
    // The database clients pick their own hosts, so the host allowlist is
    // enforced where they make the request.
    #[cfg(feature = "apis")]
    bl_apis::client::set_request_guard(crate::policy::guard_api_request);
    for (name, arity) in builtin_registrations() {
        env.define(
            name.to_string(),
            Value::NativeFunction {
                name: name.to_string(),
                arity,
            },
        );
    }
}

/// Every `(name, arity)` registration, in the order it is made. A name that
/// appears twice is defined twice and the later arity wins, so the list is
/// kept free of repeats by a test.
pub fn builtin_registrations() -> Vec<(&'static str, Arity)> {
    let mut builtins: Vec<(&'static str, Arity)> = vec![
        ("print", Arity::AtLeast(0)),
        ("println", Arity::AtLeast(0)),
        ("len", Arity::Exact(1)),
        ("ncols", Arity::Exact(1)),
        ("columns", Arity::Exact(1)),
        ("type", Arity::Exact(1)),
        ("typeof", Arity::Exact(1)),
        ("range", Arity::Range(1, 3)),
        ("map", Arity::Exact(2)),
        ("each", Arity::Exact(2)),
        ("filter", Arity::Exact(2)),
        ("flat_map", Arity::Exact(2)),
        ("scan", Arity::Exact(3)),
        ("reduce", Arity::Range(2, 3)),
        ("sort", Arity::Range(1, 2)),
        ("abs", Arity::Exact(1)),
        ("min", Arity::AtLeast(1)),
        ("max", Arity::AtLeast(1)),
        ("int", Arity::Exact(1)),
        ("float", Arity::Exact(1)),
        ("str", Arity::Exact(1)),
        ("bool", Arity::Exact(1)),
        ("push", Arity::Exact(2)),
        ("pop", Arity::Exact(1)),
        ("contains", Arity::Exact(2)),
        ("keys", Arity::Exact(1)),
        ("values", Arity::Exact(1)),
        ("reverse", Arity::Exact(1)),
        ("join", Arity::Range(1, 2)),
        ("split", Arity::Exact(2)),
        ("head", Arity::Range(1, 2)),
        ("tail", Arity::Range(1, 2)),
        ("collect", Arity::Exact(1)),
        ("next", Arity::Exact(1)),
        ("count", Arity::Exact(1)),
        ("take", Arity::Exact(2)),
        ("to_stream", Arity::Exact(1)),
        ("table", Arity::Exact(1)),
        ("to_table", Arity::Exact(1)),
        ("interval", Arity::Range(3, 4)),
        ("mutate", Arity::Exact(3)),
        ("summarize", Arity::Exact(2)),
        // List operations
        ("zip", Arity::Exact(2)),
        ("enumerate", Arity::Exact(1)),
        ("flatten", Arity::Exact(1)),
        ("chunk", Arity::Exact(2)),
        ("slice", Arity::Range(2, 3)),
        ("first", Arity::Exact(1)),
        ("last", Arity::Exact(1)),
        ("drop", Arity::Range(1, 2)),
        ("window", Arity::Exact(2)),
        ("frequencies", Arity::Exact(1)),
        ("repeat", Arity::Exact(2)),
        // HOF: count_if (dispatched in interpreter.rs)
        ("count_if", Arity::Exact(2)),
        // Column extraction
        ("col", Arity::Exact(2)),
        // Set similarity
        ("jaccard", Arity::Exact(2)),
        // HOFs: any, all, none, find, find_index, take_while (dispatched in interpreter.rs)
        ("any", Arity::Exact(2)),
        ("all", Arity::Exact(2)),
        ("none", Arity::Exact(2)),
        ("find", Arity::Exact(2)),
        ("find_index", Arity::Exact(2)),
        ("take_while", Arity::Exact(2)),
        // String operations
        ("ascii", Arity::Exact(1)),
        ("chr", Arity::Exact(1)),
        ("substr", Arity::Range(2, 3)),
        ("replace", Arity::Exact(3)),
        ("trim", Arity::Exact(1)),
        ("upper", Arity::Exact(1)),
        ("lower", Arity::Exact(1)),
        ("starts_with", Arity::Exact(2)),
        ("ends_with", Arity::Exact(2)),
        // Map/Record operations
        ("merge", Arity::Exact(2)),
        ("has_key", Arity::Exact(2)),
        ("get", Arity::Range(2, 3)),
        ("pluck", Arity::Range(2, 3)),
        ("remove_key", Arity::Exact(2)),
        ("to_string", Arity::Exact(1)),
        ("parse_json", Arity::Exact(1)),
        ("compare", Arity::Exact(2)),
        ("exit", Arity::Range(0, 1)),
        ("die", Arity::Exact(1)),
        // Error handling
        ("try_call", Arity::Exact(1)),
        ("error", Arity::Exact(1)),
        // F7: help() builtin
        ("help", Arity::Exact(1)),
        // F11: Unit builtins
        ("bp", Arity::Exact(1)),
        ("kb", Arity::Exact(1)),
        ("mb", Arity::Exact(1)),
        ("gb", Arity::Exact(1)),
        // F12: par_map, par_filter (dispatched as HOF in interpreter)
        ("par_map", Arity::Exact(2)),
        ("par_filter", Arity::Exact(2)),
        // F13: Property testing
        ("prop_test", Arity::Exact(3)),
        ("gen_int", Arity::Range(1, 3)),
        ("gen_float", Arity::Exact(0)),
        ("gen_str", Arity::Range(0, 1)),
        // F4: Range type check
        ("is_range", Arity::Exact(1)),
        ("is_enum", Arity::Exact(1)),
        // Batch 2: Set operations
        ("set", Arity::Exact(1)),
        ("union", Arity::Exact(2)),
        ("intersection", Arity::Exact(2)),
        ("difference", Arity::Exact(2)),
        ("symmetric_difference", Arity::Exact(2)),
        ("is_subset", Arity::Exact(2)),
        ("is_superset", Arity::Exact(2)),
        // Batch 2: Type predicates for new types
        ("is_set", Arity::Exact(1)),
        ("is_regex", Arity::Exact(1)),
        ("is_future", Arity::Exact(1)),
        // Batch 2: Async
        ("await_all", Arity::Exact(1)),
        // Type conversion
        ("into", Arity::Exact(2)),
        // Batch 2: Decorators
        ("memoize", Arity::Exact(1)),
        ("time_it", Arity::Exact(1)),
        ("once", Arity::Exact(1)),
        // Batch 2: Bio — genomic range queries
        ("interval_tree", Arity::Exact(1)),
        ("query_overlaps", Arity::Range(4, 4)),
        ("count_overlaps", Arity::Range(4, 4)),
        ("bulk_overlaps", Arity::Exact(2)),
        ("query_nearest", Arity::Range(3, 4)),
        ("coverage", Arity::Range(1, 4)),
        // Batch 2: Bio — sequence pattern matching
        ("motif_find", Arity::Exact(2)),
        ("motif_count", Arity::Exact(2)),
        ("consensus", Arity::Exact(1)),
        ("pwm", Arity::Exact(1)),
        ("pwm_scan", Arity::Range(2, 3)),
        // Batch 2: Bio — pipeline viz
        ("pipeline_steps", Arity::Exact(1)),
        // Language features: where (HOF alias for filter), case_when (HOF), tee
        ("where", Arity::Exact(2)),
        ("case_when", Arity::AtLeast(2)),
        ("tap", Arity::Exact(2)),
        ("inspect", Arity::Exact(2)),
        ("group_apply", Arity::Exact(3)),
        // Bio type constructors
        ("gene", Arity::Exact(1)),
        ("variant", Arity::Range(1, 4)),
        ("genome", Arity::Exact(1)),
        // Type predicates for new types
        ("is_gene", Arity::Exact(1)),
        ("is_variant", Arity::Exact(1)),
        ("is_genome", Arity::Exact(1)),
        ("is_quality", Arity::Exact(1)),
        ("is_aligned_read", Arity::Exact(1)),
        // AlignedRead builtins
        ("aligned_read", Arity::Exact(1)),
        ("to_record", Arity::Exact(1)),
        ("flagstat", Arity::Exact(1)),
        // Variant classification builtins
        ("is_snp", Arity::Exact(1)),
        ("is_indel", Arity::Exact(1)),
        ("is_transition", Arity::Exact(1)),
        ("is_transversion", Arity::Exact(1)),
        ("is_het", Arity::Exact(1)),
        ("is_hom_ref", Arity::Exact(1)),
        ("is_hom_alt", Arity::Exact(1)),
        ("is_multiallelic", Arity::Exact(1)),
        ("variant_type", Arity::Exact(1)),
        ("tstv_ratio", Arity::Exact(1)),
        ("het_hom_ratio", Arity::Exact(1)),
        ("parse_vcf_info", Arity::Exact(1)),
        // Collection: partition, sort_by (HOFs dispatched in interpreter)
        ("partition", Arity::Exact(2)),
        ("sort_by", Arity::Exact(2)),
    ];

    // Every module registers the names in its own list.
    for module in modules() {
        builtins.extend((module.list)());
    }

    // Add inline utility builtins
    builtins.push(("env", Arity::Exact(1)));
    builtins.push(("run_param", Arity::Range(1, 2)));
    builtins.push(("cwd", Arity::Exact(0)));
    builtins.push(("assert", Arity::Exact(2)));
    builtins.push(("debug", Arity::Exact(1)));

    // Native-only: sleep, compression, doctor, config
    #[cfg(feature = "native")]
    {
        builtins.push(("sleep", Arity::Exact(1)));
        builtins.push(("gzip", Arity::Exact(2)));
        builtins.push(("gunzip", Arity::Exact(2)));
        builtins.push(("bgzip", Arity::Exact(2)));
        builtins.push(("doctor", Arity::Exact(0)));
        builtins.push(("config", Arity::Range(0, 1)));
    }

    // GAP 1: Coordinate system builtins
    builtins.extend_from_slice(&[
        ("coord_bed", Arity::Exact(1)),
        ("coord_vcf", Arity::Exact(1)),
        ("coord_gff", Arity::Exact(1)),
        ("coord_sam", Arity::Exact(1)),
        ("coord_convert", Arity::Exact(2)),
        ("coord_system", Arity::Exact(1)),
        ("coord_check", Arity::Exact(2)),
        // Chromosome name normalization
        ("strip_chr", Arity::Exact(1)),
        ("add_chr", Arity::Exact(1)),
        ("normalize_chrom", Arity::Exact(1)),
    ]);

    // GAP 2: K-mer builtins
    builtins.extend_from_slice(&[
        ("kmer_encode", Arity::Exact(2)),
        ("kmer_decode", Arity::Exact(1)),
        ("kmer_rc", Arity::Exact(1)),
        ("kmer_canonical", Arity::Exact(1)),
        ("kmer_count", Arity::Range(2, 3)),
        ("kmer_distinct", Arity::Exact(2)),
        ("kmer_spectrum", Arity::Exact(1)),
        ("minimizers", Arity::Exact(3)),
    ]);

    // GAP 3: Streaming enhancements
    builtins.extend_from_slice(&[
        ("stream_chunks", Arity::Exact(2)),
        ("stream_take", Arity::Exact(2)),
        ("stream_skip", Arity::Exact(2)),
        ("stream_batch", Arity::Exact(3)), // HOF dispatched in interpreter
        ("memory_usage", Arity::Exact(0)),
    ]);

    // GAP 4: Parallel primitives
    builtins.extend_from_slice(&[
        ("scatter_by", Arity::Exact(2)), // HOF dispatched in interpreter
        ("bench", Arity::Exact(3)),      // HOF dispatched in interpreter
    ]);

    // GAP 6: Typed table columns
    builtins.extend_from_slice(&[
        ("table_col_types", Arity::Exact(1)),
        ("table_set_col_type", Arity::Exact(3)),
        ("table_validate", Arity::Exact(1)),
        ("table_schema", Arity::Exact(1)),
        ("table_cast", Arity::Exact(3)),
    ]);

    // GAP 7: Pipe fusion (explicit)
    builtins.push(("pipe_fuse", Arity::AtLeast(2)));

    // GAP 8: Data provenance
    builtins.extend_from_slice(&[
        ("with_provenance", Arity::Exact(2)),
        ("provenance", Arity::Exact(1)),
        ("provenance_chain", Arity::Exact(1)),
        ("checkpoint", Arity::Exact(2)),
        ("resume_checkpoint", Arity::Exact(1)),
    ]);

    // Add type predicate builtins
    builtins.extend_from_slice(&[
        ("is_nil", Arity::Exact(1)),
        ("is_int", Arity::Exact(1)),
        ("is_float", Arity::Exact(1)),
        ("is_num", Arity::Exact(1)),
        ("is_str", Arity::Exact(1)),
        ("is_bool", Arity::Exact(1)),
        ("is_list", Arity::Exact(1)),
        ("is_map", Arity::Exact(1)),
        ("is_record", Arity::Exact(1)),
        ("is_table", Arity::Exact(1)),
        ("is_function", Arity::Exact(1)),
        ("is_dna", Arity::Exact(1)),
        ("is_rna", Arity::Exact(1)),
        ("is_protein", Arity::Exact(1)),
        ("is_interval", Arity::Exact(1)),
        ("is_matrix", Arity::Exact(1)),
        ("is_stream", Arity::Exact(1)),
        ("is_kmer", Arity::Exact(1)),
        ("is_sparse", Arity::Exact(1)),
    ]);

    // Add bio builtins (native: full bl-bio with noodles; WASM: lightweight text parsers)
    // bl-bio is where a call lands when nothing in the runtime claims the
    // name, so it is the fallback here too: a name the runtime already
    // registered keeps the runtime's arity. Letting bl-bio's entry replace it
    // made `flank`, `gc_bias` and `vcf_filter` refuse arguments that the
    // implementation actually reached accepts.
    #[cfg(feature = "files")]
    for (name, arity) in bl_bio::bio_builtin_list() {
        if !builtins.iter().any(|(known, _)| *known == name) {
            builtins.push((name, arity));
        }
    }

    // `rank` is overloaded for Matrix (one argument) and Table (two arguments).
    // Register the union arity after both modules so neither registration hides
    // the other.
    builtins.push(("rank", Arity::Range(1, 3)));
    // Native BioLang also supports file-oriented FASTQ trimming in addition to
    // the two-argument Quality-value operation from the statistics module.
    #[cfg(feature = "files")]
    for entry in builtins
        .iter_mut()
        .filter(|(name, _)| *name == "trim_quality")
    {
        entry.1 = Arity::Range(2, 3);
    }

    builtins
}

/// Collect all known builtin function names (for "did you mean?" suggestions).
pub fn all_builtin_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = builtin_registrations()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    names.sort_unstable();
    names
}

/// Return the runtime arity for every registered builtin.
///
/// Tooling should use this instead of duplicating registration tables.
pub fn all_builtin_arities() -> Vec<(String, Arity)> {
    let mut env = Environment::new();
    register_builtins(&mut env);
    let mut arities = env
        .list_global_vars()
        .into_iter()
        .filter_map(|(name, value)| match value {
            Value::NativeFunction { arity, .. } => Some((name.to_string(), arity.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    arities.sort_by(|left, right| left.0.cmp(&right.0));
    arities.dedup_by(|left, right| left.0 == right.0);
    arities
}

/// Levenshtein edit distance between two strings.
pub(crate) fn levenshtein(a: &str, b: &str) -> usize {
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

/// Find the most similar builtin name using Levenshtein distance.
pub fn suggest_builtin(name: &str) -> Option<String> {
    let max_dist = bl_core::hints::suggestion_limit(name);
    let mut best: Option<(String, usize)> = None;
    for builtin_name in all_builtin_names() {
        let dist = levenshtein(name, builtin_name);
        if dist > 0 && dist <= max_dist && best.as_ref().is_none_or(|(_, d)| dist < *d) {
            best = Some((builtin_name.to_string(), dist));
        }
    }
    best.map(|(s, _)| s)
}

/// What `print` shows for a value. A table going straight to a terminal gets
/// a bold header and quiet scaffolding (`bl_core::term::style_table`); to a
/// file, a pipe or a captured notebook cell it is the plain text.
fn format_for_display(val: &Value) -> String {
    let text = format_for_print(val);
    if matches!(val, Value::Table(_)) && writes_to_stdout_directly() {
        bl_core::term::style_table(&text)
    } else {
        text
    }
}

/// True when `write_output` would print to the process's stdout rather than
/// to a sink or a capture buffer.
fn writes_to_stdout_directly() -> bool {
    let sink = OUTPUT_SINK.with(|cell| cell.borrow().is_some());
    let buffer = OUTPUT_BUFFER.with(|cell| cell.borrow().is_some());
    let forwards = SINK_IS_STDOUT.with(|cell| cell.get());
    !buffer && (!sink || forwards)
}

/// Format a value for print/println — human-readable, unwrapped bio types, truncated long data.
fn format_for_print(val: &Value) -> String {
    const MAX_SEQ: usize = 80;
    match val {
        Value::Str(s) => s.clone(),
        Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => {
            if seq.data.len() > MAX_SEQ {
                format!("{}... ({} total)", &seq.data[..MAX_SEQ], seq.data.len())
            } else {
                seq.data.clone()
            }
        }
        Value::Quality(scores) => {
            let ascii: String = scores.iter().map(|&b| (b + 33) as char).collect();
            if ascii.len() > MAX_SEQ {
                format!("{}... ({} total)", &ascii[..MAX_SEQ], ascii.len())
            } else {
                ascii
            }
        }
        Value::Interval(iv) => format!("{iv}"),
        Value::Gene(gene_) => {
            let bl_core::value::GeneValue {
                symbol,
                chrom,
                start,
                end,
                strand,
                biotype,
                ..
            } = &**gene_;
            // An unknown strand shows as ".", as in BED and GFF.
            let strand = if strand.is_empty() {
                "."
            } else {
                strand.as_str()
            };
            format!("{symbol} {chrom}:{start}-{end}:{strand} [{biotype}]")
        }
        Value::Variant(variant_) => {
            let bl_core::value::VariantValue {
                chrom,
                pos,
                ref_allele,
                alt_allele,
                quality,
                ..
            } = &**variant_;
            let quality = match quality {
                Some(q) => format!("{q:.0}"),
                None => ".".to_string(),
            };
            format!("{chrom}:{pos} {ref_allele}>{alt_allele} Q={quality}")
        }
        Value::Genome(genome_) => {
            let bl_core::value::GenomeValue { name, assembly, .. } = &**genome_;
            format!("{name} {assembly}")
        }
        Value::AlignedRead(r) => {
            format!("{} {}:{} {}", r.qname, r.rname, r.pos, r.cigar)
        }
        // Everything else: use Display
        other => format!("{other}"),
    }
}

/// Execute a built-in function by name.
/// A stream read to its end has nothing more to give. A builtin handed one
/// as its first argument used to see an empty stream, so `count()` said 0 the
/// second time while `collect()` raised; every consumer now raises the same
/// error. `next()` keeps answering nil at the end, which is how a loop over a
/// stream stops, and `stream_take()` gives an empty list for the same reason.
/// The builtins that only describe a value still work.
fn refuse_consumed_stream(name: &str, args: &[Value]) -> Result<()> {
    let Some(Value::Stream(stream)) = args.first() else {
        return Ok(());
    };
    if !stream.is_exhausted()
        || matches!(
            name,
            "next"
                | "stream_take"
                | "print"
                | "println"
                | "type"
                | "typeof"
                | "str"
                | "is_stream"
                | "repr"
                | "to_record"
        )
    {
        return Ok(());
    }
    Err(BioLangError::runtime(
        ErrorKind::TypeError,
        format!(
            "stream already consumed: Stream({}) has been fully iterated. \
             Streams can only be consumed once — store the result with collect() \
             on first use if you need it again.",
            stream.label
        ),
        None,
    ))
}

pub fn call_builtin(name: &str, mut args: Vec<Value>) -> Result<Value> {
    if let Some(callback) = name.strip_prefix(crate::host_callback::HOST_CALLBACK_PREFIX) {
        return crate::host_callback::call_host_callback(callback, args);
    }
    // Every builtin call funnels through here, which makes this the one place a
    // capability policy can be enforced without threading a context through the
    // whole interpreter. The default policy grants everything, so a local run is
    // unchanged; only a remote or sandboxed run narrows it.
    crate::policy::check(name, &args)?;
    refuse_consumed_stream(name, &args)?;
    crate::options::respell(name, &mut args);
    crate::options::check_call(name, &args)?;
    match name {
        "print" => {
            let parts: Vec<String> = args.iter().map(format_for_display).collect();
            write_output(&parts.join(" "));
            observe_display(&args);
            Ok(Value::Nil)
        }
        "println" => {
            let parts: Vec<String> = args.iter().map(format_for_display).collect();
            write_output(&format!("{}\n", parts.join(" ")));
            observe_display(&args);
            Ok(Value::Nil)
        }
        "len" => match &args[0] {
            // Characters, as str_len counts: len("naïve") is 5, not its 6 bytes.
            Value::Str(s) => Ok(Value::Int(s.chars().count() as i64)),
            Value::List(l) => Ok(Value::Int(l.len() as i64)),
            Value::Map(m) | Value::Record(m) => Ok(Value::Int(m.len() as i64)),
            Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => {
                Ok(Value::Int(seq.data.len() as i64))
            }
            Value::Table(t) => Ok(Value::Int(t.num_rows() as i64)),
            Value::Matrix(m) => Ok(Value::Int((m.nrow * m.ncol) as i64)),
            Value::Set(s) => Ok(Value::Int(s.len() as i64)),
            Value::Kmer(km) => Ok(Value::Int(km.k as i64)),
            Value::Interval(iv) => Ok(Value::Int((iv.end - iv.start).max(0))),
            Value::SparseMatrix(sm) => Ok(Value::Int((sm.nrow * sm.ncol) as i64)),
            Value::Range {
                start,
                end,
                inclusive,
            } => {
                let len = if *inclusive {
                    end - start + 1
                } else {
                    end - start
                };
                Ok(Value::Int(len.max(0)))
            }
            other => Err(BioLangError::type_error(
                format!("len() not supported for {}", other.type_of()),
                None,
            )),
        },
        // Alias of `ncol` (aliases.rs): one implementation, so they cannot drift.
        "ncols" => crate::table_ops::call_table_builtin("ncol", args),
        "columns" => match &args[0] {
            Value::Table(t) => Ok(Value::List(
                t.columns
                    .iter()
                    .map(|c| Value::Str(c.clone()))
                    .collect::<Vec<_>>()
                    .into(),
            )),
            Value::Record(m) | Value::Map(m) => Ok(Value::List(
                m.keys()
                    .map(|k| Value::Str(k.clone()))
                    .collect::<Vec<_>>()
                    .into(),
            )),
            other => Err(BioLangError::type_error(
                format!(
                    "columns() requires Table or Record, got {}",
                    other.type_of()
                ),
                None,
            )),
        },
        "type" | "typeof" => Ok(Value::Str(args[0].type_of().to_string())),
        "range" => {
            let (start, end, step) = match args.len() {
                1 => (0, require_int(&args[0], "range")?, 1),
                2 => (
                    require_int(&args[0], "range")?,
                    require_int(&args[1], "range")?,
                    1,
                ),
                3 => (
                    require_int(&args[0], "range")?,
                    require_int(&args[1], "range")?,
                    require_int(&args[2], "range")?,
                ),
                _ => unreachable!(),
            };
            if step == 0 {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "range step cannot be zero",
                    None,
                ));
            }
            let count = if step > 0 {
                ((end - start).max(0) as u64).div_ceil(step as u64)
            } else {
                ((start - end).max(0) as u64).div_ceil((-step) as u64)
            };
            let count = usize::try_from(count).unwrap_or(usize::MAX);
            bl_core::memory::ensure(
                count.saturating_mul(std::mem::size_of::<Value>()),
                &format!("range() of {count} numbers"),
            )?;
            let mut result = Vec::with_capacity(count);
            let mut i = start;
            if step > 0 {
                while i < end {
                    result.push(Value::Int(i));
                    i += step;
                }
            } else {
                while i > end {
                    result.push(Value::Int(i));
                    i += step;
                }
            }
            Ok(Value::List((result).into()))
        }
        "abs" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(n.abs())),
            Value::Float(f) => Ok(Value::Float(f.abs())),
            other => Err(BioLangError::type_error(
                format!("abs() requires number, got {}", other.type_of()),
                None,
            )),
        },
        "min" => {
            if args.len() == 1 {
                if let Value::List(items) = &args[0] {
                    return list_min(items);
                }
            }
            list_min(&args)
        }
        "max" => {
            if args.len() == 1 {
                if let Value::List(items) = &args[0] {
                    return list_max(items);
                }
            }
            list_max(&args)
        }
        "int" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(*n)),
            Value::Float(f) => Ok(Value::Int(*f as i64)),
            Value::Str(s) => s.parse::<i64>().map(Value::Int).map_err(|_| {
                BioLangError::type_error(format!("cannot convert '{s}' to Int"), None)
            }),
            Value::Bool(b) => Ok(Value::Int(if *b { 1 } else { 0 })),
            other => Err(BioLangError::type_error(
                format!("cannot convert {} to Int", other.type_of()),
                None,
            )),
        },
        "float" => match &args[0] {
            Value::Float(f) => Ok(Value::Float(*f)),
            Value::Int(n) => Ok(Value::Float(*n as f64)),
            Value::Str(s) => s.parse::<f64>().map(Value::Float).map_err(|_| {
                BioLangError::type_error(format!("cannot convert '{s}' to Float"), None)
            }),
            Value::Bool(b) => Ok(Value::Float(if *b { 1.0 } else { 0.0 })),
            other => Err(BioLangError::type_error(
                format!("cannot convert {} to Float", other.type_of()),
                None,
            )),
        },
        // str() converts to a string, so a sequence yields its residues.
        //
        // It used to defer to Display, which renders `dna"ACGT"` as "DNA(ACGT)"
        // to show the type. That is useful when printing a value on its own,
        // but as a conversion it is a trap: `substr(str(seq), ...)` silently
        // sliced the wrapper, and printed results disagreed with the expected
        // values beside them. Display is unchanged, so `println(seq)` still
        // reports the type.
        "str" | "to_string" => Ok(Value::Str(match &args[0] {
            Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => seq.data.clone(),
            other => format!("{other}"),
        })),
        "bool" => Ok(Value::Bool(args[0].is_truthy())),
        "parse_json" => {
            let s = match &args[0] {
                Value::Str(s) => s.as_str(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("parse_json() requires Str, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            match serde_json::from_str::<serde_json::Value>(s) {
                Ok(json_val) => Ok(json_to_value(json_val)),
                Err(e) => Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("parse_json: {e}"),
                    None,
                )),
            }
        }
        "compare" => {
            let ord = match (&args[0], &args[1]) {
                (Value::Int(a), Value::Int(b)) => a.cmp(b),
                (Value::Float(a), Value::Float(b)) => {
                    a.order(b)
                }
                (Value::Str(a), Value::Str(b)) => a.cmp(b),
                (Value::Int(a), Value::Float(b)) => (*a as f64)
                    .order(b),
                (Value::Float(a), Value::Int(b)) => a
                    .order(&(*b as f64)),
                _ => {
                    return Err(BioLangError::type_error(
                        format!(
                            "compare() requires comparable types, got {} and {}",
                            args[0].type_of(),
                            args[1].type_of()
                        ),
                        None,
                    ))
                }
            };
            Ok(Value::Int(match ord {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            }))
        }
        "exit" => {
            let code = if args.is_empty() {
                0
            } else {
                require_int(&args[0], "exit")? as i32
            };
            #[cfg(target_arch = "wasm32")]
            {
                return Err(BioLangError::runtime(
                    ErrorKind::IOError,
                    format!(
                        "exit({code}) requested, but a browser or WASM session cannot terminate its host process"
                    ),
                    None,
                ));
            }
            #[cfg(not(target_arch = "wasm32"))]
            std::process::exit(code);
        }
        // Stop because something is wrong, and say so.
        //
        // `exit(1)` ends the process with a status nobody reads on a terminal,
        // and `assert` frames a bad input as an internal contract violation and
        // prints a stack trace. Neither fits "this data is not what I need",
        // which is the ordinary case in a script. die() writes the reason to
        // stderr - so it survives a redirected stdout - and exits 1.
        "die" => {
            let message = match &args[0] {
                Value::Str(s) => s.to_string(),
                other => other.to_string(),
            };
            #[cfg(target_arch = "wasm32")]
            {
                return Err(BioLangError::runtime(
                    ErrorKind::AssertionFailed,
                    message,
                    None,
                ));
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                eprintln!("{message}");
                std::process::exit(1);
            }
        }
        "into" => {
            let target = match &args[1] {
                Value::Str(s) => s.as_str(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("into() requires type name as Str, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            match target {
                "List" | "list" => match &args[0] {
                    Value::List(_) => Ok(args[0].clone()),
                    Value::Set(items) => Ok(Value::List((items.clone()).into())),
                    Value::Tuple(items) => Ok(Value::List((items.clone()).into())),
                    Value::Range { start, end, .. } => Ok(Value::List(
                        (*start..*end).map(Value::Int).collect::<Vec<_>>().into(),
                    )),
                    other => Ok(Value::List((vec![other.clone()]).into())),
                },
                "Set" | "set" => match &args[0] {
                    Value::Set(_) => Ok(args[0].clone()),
                    Value::List(items) => {
                        let mut result = Vec::new();
                        for item in items.iter() {
                            if !result.contains(item) {
                                bl_core::memory::room(&mut result, "the result")?;
                                result.push(item.clone());
                            }
                        }
                        Ok(Value::Set(result))
                    }
                    other => Ok(Value::Set(vec![other.clone()])),
                },
                "Table" | "table" => match &args[0] {
                    Value::Table(_) => Ok(args[0].clone()),
                    Value::List(items) => {
                        // List of Records -> Table
                        if let Some(Value::Record(first)) = items.first() {
                            // The first record's fields, in written order.
                            let columns: Vec<String> = first.keys().cloned().collect();
                            let mut rows = Vec::new();
                            for item in items.iter() {
                                if let Value::Record(map) = item {
                                    let row: Vec<Value> = columns
                                        .iter()
                                        .map(|c| map.get(c).cloned().unwrap_or(Value::Nil))
                                        .collect();
                                    rows.push(row);
                                }
                            }
                            Ok(Value::Table(bl_core::value::Table::new(columns, rows)))
                        } else {
                            Ok(Value::Table(bl_core::value::Table::new(
                                vec!["value".into()],
                                items.iter().map(|v| vec![v.clone()]).collect(),
                            )))
                        }
                    }
                    other => Err(BioLangError::type_error(
                        format!("cannot convert {} into Table", other.type_of()),
                        None,
                    )),
                },
                // Sequences: text goes through the checking constructor, and
                // DNA and RNA convert by transcription (T <-> U).
                "DNA" | "dna" => match &args[0] {
                    Value::DNA(_) => Ok(args[0].clone()),
                    Value::RNA(s) => Ok(Value::DNA(bl_core::value::BioSequence {
                        data: s.data.replace('U', "T").replace('u', "t"),
                    })),
                    Value::Str(s) => call_builtin("dna", vec![Value::Str(s.clone())]),
                    other => Err(BioLangError::type_error(
                        format!("cannot convert {} into DNA", other.type_of()),
                        None,
                    )),
                },
                "RNA" | "rna" => match &args[0] {
                    Value::RNA(_) => Ok(args[0].clone()),
                    Value::DNA(s) => Ok(Value::RNA(bl_core::value::BioSequence {
                        data: s.data.replace('T', "U").replace('t', "u"),
                    })),
                    Value::Str(s) => call_builtin("rna", vec![Value::Str(s.clone())]),
                    other => Err(BioLangError::type_error(
                        format!("cannot convert {} into RNA", other.type_of()),
                        None,
                    )),
                },
                "Protein" | "protein" => match &args[0] {
                    Value::Protein(_) => Ok(args[0].clone()),
                    Value::Str(s) => call_builtin("protein", vec![Value::Str(s.clone())]),
                    Value::DNA(_) | Value::RNA(_) => Err(BioLangError::type_error(
                        "a nucleotide sequence becomes a protein by translation: use translate()",
                        None,
                    )),
                    other => Err(BioLangError::type_error(
                        format!("cannot convert {} into Protein", other.type_of()),
                        None,
                    )),
                },
                "Str" | "str" | "String" => Ok(Value::Str(format!("{}", args[0]))),
                "Int" | "int" => match &args[0] {
                    Value::Int(_) => Ok(args[0].clone()),
                    Value::Float(f) => Ok(Value::Int(*f as i64)),
                    Value::Str(s) => s.parse::<i64>().map(Value::Int).map_err(|_| {
                        BioLangError::type_error(format!("cannot convert '{s}' to Int"), None)
                    }),
                    Value::Bool(b) => Ok(Value::Int(if *b { 1 } else { 0 })),
                    other => Err(BioLangError::type_error(
                        format!("cannot convert {} to Int", other.type_of()),
                        None,
                    )),
                },
                "Float" | "float" => match &args[0] {
                    Value::Float(_) => Ok(args[0].clone()),
                    Value::Int(n) => Ok(Value::Float(*n as f64)),
                    Value::Str(s) => s.parse::<f64>().map(Value::Float).map_err(|_| {
                        BioLangError::type_error(format!("cannot convert '{s}' to Float"), None)
                    }),
                    Value::Bool(b) => Ok(Value::Float(if *b { 1.0 } else { 0.0 })),
                    other => Err(BioLangError::type_error(
                        format!("cannot convert {} to Float", other.type_of()),
                        None,
                    )),
                },
                "Record" | "record" => match &args[0] {
                    Value::Record(_) | Value::Map(_) => Ok(args[0].clone()),
                    other => Err(BioLangError::type_error(
                        format!("cannot convert {} into Record", other.type_of()),
                        None,
                    )),
                },
                other => Err(BioLangError::type_error(
                    format!("into(): unknown target type '{other}'"),
                    None,
                )),
            }
        }
        "push" => {
            // Move both arguments out rather than cloning them. Cloning the
            // list handle left the vector with two owners, so make_mut copied
            // every element — which turned building a list one element at a
            // time, the commonest shape in the examples, into quadratic work.
            let mut args = args;
            let item = args.pop().expect("push takes two arguments");
            match args.pop().expect("push takes two arguments") {
                Value::List(mut list) => {
                    Arc::make_mut(&mut list).push(item);
                    Ok(Value::List(list))
                }
                other => Err(BioLangError::type_error(
                    format!("push() requires List, got {}", other.type_of()),
                    None,
                )),
            }
        }
        "pop" => {
            let mut list = match &args[0] {
                Value::List(l) => l.clone(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("pop() requires List, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            Arc::make_mut(&mut list).pop();
            Ok(Value::List(list))
        }
        "contains" => match (&args[0], &args[1]) {
            (Value::List(list), val) => Ok(Value::Bool(list.contains(val))),
            (Value::Set(items), val) => Ok(Value::Bool(items.contains(val))),
            (Value::Str(s), Value::Str(sub)) => Ok(Value::Bool(s.contains(sub.as_str()))),
            (Value::Map(m), Value::Str(key)) | (Value::Record(m), Value::Str(key)) => {
                Ok(Value::Bool(m.contains_key(key)))
            }
            (a, _) => Err(BioLangError::type_error(
                format!("contains() not supported for {}", a.type_of()),
                None,
            )),
        },
        // A Map is a HashMap, so raw iteration order varies between runs and
        // even between two calls on the same value. Both of these sort by key:
        // that makes each one reproducible, and it makes `keys()` and
        // `values()` line up positionally, which callers already assume.
        "keys" => match &args[0] {
            Value::Map(m) | Value::Record(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort_unstable();
                Ok(Value::List(
                    keys.into_iter()
                        .map(|k| Value::Str(k.clone()))
                        .collect::<Vec<_>>()
                        .into(),
                ))
            }
            other => Err(BioLangError::type_error(
                format!("keys() requires Map or Record, got {}", other.type_of()),
                None,
            )),
        },
        "values" => match &args[0] {
            Value::Map(m) | Value::Record(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort_unstable();
                Ok(Value::List(
                    keys.into_iter()
                        .map(|k| m[k].clone())
                        .collect::<Vec<_>>()
                        .into(),
                ))
            }
            other => Err(BioLangError::type_error(
                format!("values() requires Map or Record, got {}", other.type_of()),
                None,
            )),
        },
        "reverse" => match &args[0] {
            Value::List(l) => {
                let mut r = l.clone();
                Arc::make_mut(&mut r).reverse();
                Ok(Value::List(r))
            }
            Value::Str(s) => Ok(Value::Str(s.chars().rev().collect())),
            Value::Table(t) => {
                let mut rows = t.rows.to_vec();
                rows.reverse();
                Ok(Value::Table(Table::new(t.columns.clone(), rows)))
            }
            other => Err(BioLangError::type_error(
                format!("reverse() not supported for {}", other.type_of()),
                None,
            )),
        },
        "join" => {
            let sep = if args.len() > 1 {
                match &args[1] {
                    Value::Str(s) => s.clone(),
                    other => {
                        return Err(BioLangError::type_error(
                            format!("join() separator must be Str, got {}", other.type_of()),
                            None,
                        ))
                    }
                }
            } else {
                String::new()
            };
            match &args[0] {
                Value::List(items) => {
                    let strs: Vec<String> = items.iter().map(|v| format!("{v}")).collect();
                    Ok(Value::Str(strs.join(&sep)))
                }
                Value::Table(t) => {
                    let strs: Vec<String> =
                        table_to_records(t).iter().map(|v| format!("{v}")).collect();
                    Ok(Value::Str(strs.join(&sep)))
                }
                other => Err(BioLangError::type_error(
                    format!("join() requires List or Table, got {}", other.type_of()),
                    None,
                )),
            }
        }
        "split" => match (&args[0], &args[1]) {
            // An empty separator splits between characters, as in JavaScript:
            // Rust's split would also give an empty string at each end.
            (Value::Str(s), Value::Str(sep)) if sep.is_empty() => Ok(Value::List(
                s.chars()
                    .map(|c| Value::Str(c.to_string()))
                    .collect::<Vec<_>>()
                    .into(),
            )),
            (Value::Str(s), Value::Str(sep)) => Ok(Value::List(
                s.split(sep.as_str())
                    .map(|p| Value::Str(p.to_string()))
                    .collect::<Vec<_>>()
                    .into(),
            )),
            _ => Err(BioLangError::type_error(
                "split() requires (Str, Str)",
                None,
            )),
        },
        "ascii" => match &args[0] {
            Value::Str(s) => {
                let c = s.chars().next().ok_or_else(|| {
                    BioLangError::runtime(
                        ErrorKind::TypeError,
                        "ascii() requires non-empty string",
                        None,
                    )
                })?;
                Ok(Value::Int(c as i64))
            }
            _ => Err(BioLangError::type_error("ascii() requires Str", None)),
        },
        "chr" => {
            let code = require_int(&args[0], "chr")? as u32;
            let c = char::from_u32(code).ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("chr({code}): invalid code point"),
                    None,
                )
            })?;
            Ok(Value::Str(c.to_string()))
        }
        "substr" => match &args[0] {
            Value::Str(s) => {
                let start = bl_core::bio_rows::whole_number(&args[1], "substr")?;
                let chars: Vec<char> = s.chars().collect();
                let end = if args.len() > 2 {
                    start
                        .saturating_add(bl_core::bio_rows::whole_number(&args[2], "substr")?)
                        .min(chars.len())
                } else {
                    chars.len()
                };
                let slice: String = chars.get(start..end).unwrap_or(&[]).iter().collect();
                Ok(Value::Str(slice))
            }
            _ => Err(BioLangError::type_error("substr() requires Str", None)),
        },
        "replace" => match (&args[0], &args[1], &args[2]) {
            (Value::Str(s), Value::Str(from), Value::Str(to)) => {
                Ok(Value::Str(s.replace(from.as_str(), to.as_str())))
            }
            _ => Err(BioLangError::type_error(
                "replace() requires (Str, Str, Str)",
                None,
            )),
        },
        "trim" => match &args[0] {
            Value::Str(s) => Ok(Value::Str(s.trim().to_string())),
            _ => Err(BioLangError::type_error("trim() requires Str", None)),
        },
        "upper" => match &args[0] {
            Value::Str(s) => Ok(Value::Str(s.to_uppercase())),
            _ => Err(BioLangError::type_error("upper() requires Str", None)),
        },
        "lower" => match &args[0] {
            Value::Str(s) => Ok(Value::Str(s.to_lowercase())),
            _ => Err(BioLangError::type_error("lower() requires Str", None)),
        },
        "starts_with" => match (&args[0], &args[1]) {
            (Value::Str(s), Value::Str(prefix)) => Ok(Value::Bool(s.starts_with(prefix.as_str()))),
            _ => Err(BioLangError::type_error(
                "starts_with() requires (Str, Str)",
                None,
            )),
        },
        "ends_with" => match (&args[0], &args[1]) {
            (Value::Str(s), Value::Str(suffix)) => Ok(Value::Bool(s.ends_with(suffix.as_str()))),
            _ => Err(BioLangError::type_error(
                "ends_with() requires (Str, Str)",
                None,
            )),
        },
        "head" => {
            let n = if args.len() > 1 {
                bl_core::bio_rows::whole_number(&args[1], "head")?
            } else {
                5
            };
            match &args[0] {
                Value::List(l) => Ok(Value::List(
                    l.iter().take(n).cloned().collect::<Vec<_>>().into(),
                )),
                Value::Table(t) => {
                    let rows = t.rows.iter().take(n).cloned().collect();
                    // Keeps the variable dictionary, as select and arrange do.
                    Ok(Value::Table(
                        Table::new(t.columns.clone(), rows).with_meta(t.meta.clone()),
                    ))
                }
                Value::Stream(s) => {
                    let mut items = Vec::new();
                    for _ in 0..n {
                        match s.next_checked()? {
                            Some(v) => {
                                bl_core::memory::room(&mut items, "the result")?;
                                items.push(v);
                            }
                            None => break,
                        }
                    }
                    Ok(Value::List((items).into()))
                }
                other => Err(BioLangError::type_error(
                    format!(
                        "head() requires List, Table, or Stream, got {}",
                        other.type_of()
                    ),
                    None,
                )),
            }
        }
        "tail" => {
            let n = if args.len() > 1 {
                bl_core::bio_rows::whole_number(&args[1], "tail")?
            } else {
                5
            };
            match &args[0] {
                Value::List(l) => {
                    let skip = l.len().saturating_sub(n);
                    Ok(Value::List(
                        l.iter().skip(skip).cloned().collect::<Vec<_>>().into(),
                    ))
                }
                Value::Table(t) => {
                    let skip = t.rows.len().saturating_sub(n);
                    let rows = t.rows.iter().skip(skip).cloned().collect();
                    Ok(Value::Table(
                        Table::new(t.columns.clone(), rows).with_meta(t.meta.clone()),
                    ))
                }
                other => Err(BioLangError::type_error(
                    format!("tail() requires List or Table, got {}", other.type_of()),
                    None,
                )),
            }
        }
        "collect" => match args.into_iter().next().unwrap() {
            Value::Stream(s) => {
                if s.is_exhausted() {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        format!(
                            "stream already consumed: Stream({}) has been fully iterated. \
                             Streams can only be consumed once — store the result with collect() \
                             on first use if you need it again.",
                            s.label
                        ),
                        None,
                    ));
                }
                let items = s.try_collect_all()?;
                if items.len() > 1_000_000 {
                    eprintln!(
                        "{} collect() materialized {} items into memory.",
                        bl_core::term::warning_label(),
                        items.len()
                    );
                    eprintln!(
                        "  Tip: Use head(n) or take(n) before collect() to limit memory usage."
                    );
                }
                Ok(Value::List((items).into()))
            }
            Value::List(l) => Ok(Value::List(l)),
            Value::Set(items) => Ok(Value::List(items.into())),
            Value::Table(t) => Ok(Value::Table(t)), // pass through
            Value::Range {
                start,
                end,
                inclusive,
            } => {
                let end_val = if inclusive { end + 1 } else { end };
                let count = (end_val - start).max(0) as u64;
                if count > 10_000_000 {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        format!(
                            "collect() on range would produce {count} elements (limit: 10,000,000). \
                             Use a smaller range or process with head()/take()."
                        ),
                        None,
                    ));
                }
                Ok(Value::List(
                    (start..end_val).map(Value::Int).collect::<Vec<_>>().into(),
                ))
            }
            other => Err(BioLangError::type_error(
                format!(
                    "collect() requires Stream, List, Set, Table, or Range, got {}",
                    other.type_of()
                ),
                None,
            )),
        },
        "next" => match &args[0] {
            Value::Stream(s) => Ok(s.next_checked()?.unwrap_or(Value::Nil)),
            other => Err(BioLangError::type_error(
                format!("next() requires Stream, got {}", other.type_of()),
                None,
            )),
        },
        "count" => match &args[0] {
            Value::Stream(s) => {
                let mut n = 0i64;
                while s.next_checked()?.is_some() {
                    n += 1;
                }
                Ok(Value::Int(n))
            }
            Value::List(l) => Ok(Value::Int(l.len() as i64)),
            Value::Table(t) => Ok(Value::Int(t.num_rows() as i64)),
            other => Err(BioLangError::type_error(
                format!(
                    "count() requires Stream, List, or Table, got {}",
                    other.type_of()
                ),
                None,
            )),
        },
        "take" => {
            let n = bl_core::bio_rows::whole_number(&args[1], "take")?;
            match args.into_iter().next().unwrap() {
                Value::Stream(s) => {
                    let mut items = Vec::new();
                    for _ in 0..n {
                        match s.next_checked()? {
                            Some(v) => {
                                bl_core::memory::room(&mut items, "the result")?;
                                items.push(v);
                            }
                            None => break,
                        }
                    }
                    Ok(Value::List((items).into()))
                }
                Value::List(l) => Ok(Value::List(
                    l.iter().take(n).cloned().collect::<Vec<_>>().into(),
                )),
                Value::Table(t) => {
                    let rows = t.rows.iter().take(n).cloned().collect();
                    Ok(Value::Table(Table::new(t.columns, rows)))
                }
                other => Err(BioLangError::type_error(
                    format!(
                        "take() requires Stream, List, or Table, got {}",
                        other.type_of()
                    ),
                    None,
                )),
            }
        }
        "to_stream" => match args.into_iter().next().unwrap() {
            Value::List(l) => Ok(Value::Stream(StreamValue::from_list(
                "list",
                (l).as_ref().clone(),
            ))),
            Value::Table(t) => {
                let records = table_to_records(&t);
                Ok(Value::Stream(StreamValue::from_list("table", records)))
            }
            Value::Stream(s) => Ok(Value::Stream(s)),
            other => Err(BioLangError::type_error(
                format!(
                    "to_stream() requires List or Table, got {}",
                    other.type_of()
                ),
                None,
            )),
        },
        "table" | "to_table" => {
            match &args[0] {
                // Already a table: nothing to do.
                Value::Table(_) => Ok(args[0].clone()),
                Value::Matrix(matrix) => Ok(crate::matrix::named_table(matrix)),
                // table([{a: 1, b: 2}, ...]) — List of Records (row-oriented)
                Value::List(items) => {
                    let mut recs: Vec<RecordMap> = Vec::new();
                    for item in items.iter() {
                        match item {
                            Value::Record(map) => recs.push(map.as_ref().clone()),
                            // What read_vcf returns.
                            Value::Variant(variant) => recs.push(variant.to_record()),
                            other => {
                                return Err(BioLangError::type_error(
                                    format!(
                                        "table() requires List of Records, found {}",
                                        other.type_of()
                                    ),
                                    None,
                                ))
                            }
                        }
                    }
                    Ok(Value::Table(Table::from_records(&recs)))
                }
                // table({a: [1,2], b: [3,4]}) — Record of Lists (column-oriented, Polars-style)
                Value::Record(map) | Value::Map(map) => {
                    // Columns in the order they were written, as R's
                    // data.frame() keeps them. A RecordMap keeps insertion
                    // order, so the same record builds the same table on every
                    // run. (Columns were sorted by name when records were
                    // HashMaps, whose order changed between runs.)
                    let columns: Vec<String> = map.keys().cloned().collect();
                    if columns.is_empty() {
                        return Ok(Value::Table(Table::new(vec![], vec![])));
                    }
                    let col_data: Vec<&Vec<Value>> = columns
                        .iter()
                        .map(|c| match map.get(c).unwrap() {
                            Value::List(items) => Ok(items.as_ref()),
                            _ => Err(BioLangError::type_error(
                                "table() column values must be Lists",
                                None,
                            )),
                        })
                        .collect::<Result<Vec<_>>>()?;
                    let n = col_data[0].len();
                    let mut rows = Vec::with_capacity(n);
                    for i in 0..n {
                        let row: Vec<Value> = col_data
                            .iter()
                            .map(|col| col.get(i).cloned().unwrap_or(Value::Nil))
                            .collect();
                        rows.push(row);
                    }
                    Ok(Value::Table(Table::new(columns, rows)))
                }
                Value::Stream(s) => {
                    let mut recs: Vec<RecordMap> = Vec::new();
                    while let Some(item) = s.next_checked()? {
                        match item {
                            Value::Record(map) => recs.push(map.as_ref().clone()),
                            other => {
                                return Err(BioLangError::type_error(
                                    format!(
                                        "table() requires Stream of Records, found {}",
                                        other.type_of()
                                    ),
                                    None,
                                ))
                            }
                        }
                        if recs.len() > 1_000_000 {
                            eprintln!(
                                "{} table() materialized {} records from stream.",
                                bl_core::term::warning_label(),
                                recs.len()
                            );
                            eprintln!("  Tip: Use head(n) before table() to limit memory usage.");
                        }
                    }
                    Ok(Value::Table(Table::from_records(&recs)))
                }
                other => Err(BioLangError::type_error(
                    format!(
                        "table() requires List, Record, or Stream, got {}",
                        other.type_of()
                    ),
                    None,
                )),
            }
        }
        "interval" => {
            let Some(chrom) = args[0].as_name().map(|name| name.into_owned()) else {
                return Err(BioLangError::type_error(
                    format!("interval() chrom must be Str, got {}", args[0].type_of()),
                    None,
                ));
            };
            if chrom.is_empty() {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "interval() chrom must not be empty",
                    None,
                ));
            }
            let start = require_int(&args[1], "interval")?;
            let end = require_int(&args[2], "interval")?;
            if start < 0 {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("interval() start must be non-negative, got {start}"),
                    None,
                ));
            }
            if end < start {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("interval() end ({end}) must be >= start ({start})"),
                    None,
                ));
            }
            let strand = if args.len() > 3 {
                match &args[3] {
                    Value::Str(s) => match s.as_str() {
                        "+" => Strand::Plus,
                        "-" => Strand::Minus,
                        _ => Strand::Unknown,
                    },
                    _ => Strand::Unknown,
                }
            } else {
                Strand::Unknown
            };
            Ok(Value::Interval(GenomicInterval {
                chrom,
                start,
                end,
                strand,
            }))
        }
        // ── Inline utility builtins ──────────────────────────────
        "cwd" => match std::env::current_dir() {
            Ok(p) => Ok(Value::Str(p.to_string_lossy().to_string())),
            Err(e) => Err(BioLangError::runtime(
                ErrorKind::IOError,
                format!("cwd(): {e}"),
                None,
            )),
        },
        "env" => {
            let name = match &args[0] {
                Value::Str(s) => s,
                other => {
                    return Err(BioLangError::type_error(
                        format!("env() requires Str, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            match std::env::var(name) {
                Ok(val) => Ok(Value::Str(val)),
                Err(_) => Ok(Value::Nil),
            }
        }
        "run_param" => {
            let name = match &args[0] {
                Value::Str(name) => name,
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "run_param() requires a parameter name (Str), got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let value = RUN_PARAMETERS.with(|cell| cell.borrow().get(name).cloned());
            Ok(value.unwrap_or_else(|| args.get(1).cloned().unwrap_or(Value::Nil)))
        }
        "assert" => {
            if !args[0].is_truthy() {
                let msg = match &args[1] {
                    Value::Str(s) => s.clone(),
                    other => format!("{other}"),
                };
                Err(BioLangError::runtime(ErrorKind::AssertionFailed, msg, None))
            } else {
                Ok(Value::Nil)
            }
        }
        "debug" => {
            let val = &args[0];
            eprintln!("[{}] {}", val.type_of(), val);
            Ok(val.clone())
        }
        #[cfg(feature = "native")]
        "sleep" => {
            let ms = require_int(&args[0], "sleep")?;
            if ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(ms as u64));
            }
            Ok(Value::Nil)
        }
        #[cfg(feature = "native")]
        "gzip" | "bgzip" => {
            let input = match &args[0] {
                Value::Str(s) => s.as_str(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("{name}() input requires Str, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let output = match &args[1] {
                Value::Str(s) => s.as_str(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("{name}() output requires Str, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            // bgzip is blocked gzip: the only kind an index can seek into.
            // It used to share gzip's writer, and the result could not be
            // indexed by tabix or by index_file().
            if name == "bgzip" {
                bl_bio::region::bgzip_file(input, output)?;
                return Ok(Value::Str(output.to_string()));
            }
            let mut data = std::fs::File::open(input).map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("{name}() read failed: {e}"),
                    None,
                )
            })?;
            let file = NewFile::create(output).map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("{name}() create failed: {e}"),
                    None,
                )
            })?;
            let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
            std::io::copy(&mut data, &mut encoder).map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("{name}() compress failed: {e}"),
                    None,
                )
            })?;
            encoder.finish().and_then(NewFile::finish).map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("{name}() finish failed: {e}"),
                    None,
                )
            })?;
            Ok(Value::Str(output.to_string()))
        }
        #[cfg(feature = "native")]
        "gunzip" => {
            let input = match &args[0] {
                Value::Str(s) => s.as_str(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("gunzip() input requires Str, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let output = match &args[1] {
                Value::Str(s) => s.as_str(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("gunzip() output requires Str, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let file = std::fs::File::open(input).map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("gunzip() open failed: {e}"),
                    None,
                )
            })?;
            let mut decoder = flate2::read::MultiGzDecoder::new(file);
            let mut out = NewFile::create(output).map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("gunzip() create failed: {e}"),
                    None,
                )
            })?;
            // A piece at a time, so a file of any size can be unpacked.
            std::io::copy(&mut decoder, &mut out)
                .and_then(|_| out.finish())
                .map_err(|e| {
                    BioLangError::runtime(
                        ErrorKind::IOError,
                        format!("gunzip() decompress failed: {e}"),
                        None,
                    )
                })?;
            Ok(Value::Str(output.to_string()))
        }
        #[cfg(feature = "native")]
        "doctor" => builtin_doctor(),
        #[cfg(feature = "native")]
        "config" => builtin_config(args),
        // ── List operations ───────────────────────────────────────
        "zip" => {
            let list_a = match &args[0] {
                Value::List(l) => l.clone(),
                Value::Table(t) => (table_to_records(t)).into(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("zip() requires List or Table, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let list_b = match &args[1] {
                Value::List(l) => l.clone(),
                Value::Table(t) => (table_to_records(t)).into(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("zip() requires List or Table, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let pairs: Vec<Value> = list_a
                .iter()
                .zip(list_b.iter())
                .map(|(a, b)| Value::List((vec![a.clone(), b.clone()]).into()))
                .collect();
            Ok(Value::List(pairs.into()))
        }
        "enumerate" => {
            let owned;
            let items = match &args[0] {
                Value::List(l) => l,
                Value::Table(t) => {
                    owned = table_to_records(t);
                    &owned
                }
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "enumerate() requires List or Table, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let result: Vec<Value> = items
                .iter()
                .enumerate()
                .map(|(i, v)| Value::List((vec![Value::Int(i as i64), v.clone()]).into()))
                .collect();
            Ok(Value::List((result).into()))
        }
        "flatten" => {
            let items = match &args[0] {
                Value::List(l) => l.clone(),
                Value::Table(t) => (table_to_records(t)).into(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("flatten() requires List or Table, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let mut result = Vec::new();
            for item in items.iter() {
                match item {
                    Value::List(inner) => result.extend(inner.iter().cloned()),
                    other => result.push(other.clone()),
                }
            }
            Ok(Value::List((result).into()))
        }
        "chunk" => {
            // A sequence splits into pieces of the same kind (codons from DNA),
            // the last one short when the length is not a multiple of size.
            let pieces = |text: &str| -> Result<Vec<String>> {
                let size = require_int(&args[1], "chunk")?;
                if size <= 0 {
                    return Err(BioLangError::runtime(
                        ErrorKind::TypeError,
                        "chunk() size must be > 0",
                        None,
                    ));
                }
                let chars: Vec<char> = text.chars().collect();
                Ok(chars
                    .chunks(size as usize)
                    .map(|c| c.iter().collect())
                    .collect())
            };
            let sequence = |data: String| bl_core::value::BioSequence { data };
            let split: Option<Vec<Value>> = match &args[0] {
                Value::DNA(s) => Some(
                    pieces(&s.data)?
                        .into_iter()
                        .map(|p| Value::DNA(sequence(p)))
                        .collect(),
                ),
                Value::RNA(s) => Some(
                    pieces(&s.data)?
                        .into_iter()
                        .map(|p| Value::RNA(sequence(p)))
                        .collect(),
                ),
                Value::Protein(s) => Some(
                    pieces(&s.data)?
                        .into_iter()
                        .map(|p| Value::Protein(sequence(p)))
                        .collect(),
                ),
                Value::Str(s) => Some(pieces(s)?.into_iter().map(Value::Str).collect()),
                _ => None,
            };
            if let Some(split) = split {
                return Ok(Value::List(split.into()));
            }
            let owned;
            let items = match &args[0] {
                Value::List(l) => l,
                Value::Table(t) => {
                    owned = table_to_records(t);
                    &owned
                }
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "chunk() requires a List, Table, sequence or Str, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let size = bl_core::bio_rows::whole_number(&args[1], "chunk")?;
            if size == 0 {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "chunk() size must be > 0",
                    None,
                ));
            }
            let chunks: Vec<Value> = items
                .chunks(size)
                .map(|c| Value::List((c.to_vec()).into()))
                .collect();
            Ok(Value::List((chunks).into()))
        }
        "first" => match &args[0] {
            Value::List(l) => Ok(l.first().cloned().unwrap_or(Value::Nil)),
            Value::Table(t) => {
                if t.rows.is_empty() {
                    Ok(Value::Nil)
                } else {
                    Ok(Value::Record((t.row_to_record(0)).into()))
                }
            }
            Value::Stream(s) => Ok(s.next_checked()?.unwrap_or(Value::Nil)),
            other => Err(BioLangError::type_error(
                format!(
                    "first() requires List, Table, or Stream, got {}",
                    other.type_of()
                ),
                None,
            )),
        },
        "last" => match &args[0] {
            Value::List(l) => Ok(l.last().cloned().unwrap_or(Value::Nil)),
            Value::Table(t) => {
                if t.rows.is_empty() {
                    Ok(Value::Nil)
                } else {
                    Ok(Value::Record((t.row_to_record(t.rows.len() - 1)).into()))
                }
            }
            Value::Stream(s) => {
                let mut last_val = Value::Nil;
                while let Some(v) = s.next_checked()? {
                    last_val = v;
                }
                Ok(last_val)
            }
            other => Err(BioLangError::type_error(
                format!(
                    "last() requires List, Table, or Stream, got {}",
                    other.type_of()
                ),
                None,
            )),
        },
        "drop" => {
            let n = if args.len() > 1 {
                bl_core::bio_rows::whole_number(&args[1], "drop")?
            } else {
                1
            };
            match &args[0] {
                Value::List(l) => {
                    let start = n.min(l.len());
                    Ok(Value::List((l[start..].to_vec()).into()))
                }
                Value::Table(t) => {
                    let start = n.min(t.rows.len());
                    let rows = t.rows[start..].to_vec();
                    Ok(Value::Table(Table::new(t.columns.clone(), rows)))
                }
                other => Err(BioLangError::type_error(
                    format!("drop() requires List or Table, got {}", other.type_of()),
                    None,
                )),
            }
        }
        "window" => {
            // Handle bio sequences: convert to list of single-char sequences
            if let Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) = &args[0] {
                let size = bl_core::bio_rows::whole_number(&args[1], "window")?;
                if size == 0 || size > seq.data.len() {
                    return Ok(Value::List((vec![]).into()));
                }
                let windows: Vec<Value> = (0..=seq.data.len() - size)
                    .map(|i| {
                        let sub = bl_core::value::BioSequence {
                            data: seq.data[i..i + size].to_string(),
                        };
                        match &args[0] {
                            Value::DNA(_) => Value::DNA(sub),
                            Value::RNA(_) => Value::RNA(sub),
                            Value::Protein(_) => Value::Protein(sub),
                            _ => unreachable!(),
                        }
                    })
                    .collect();
                return Ok(Value::List((windows).into()));
            }
            let owned;
            let items = match &args[0] {
                Value::List(l) => l,
                Value::Table(t) => {
                    owned = table_to_records(t);
                    &owned
                }
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "window() requires List, Table, or bio sequence, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let size = bl_core::bio_rows::whole_number(&args[1], "window")?;
            if size == 0 {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "window() size must be > 0",
                    None,
                ));
            }
            if items.len() < size {
                return Ok(Value::List((vec![]).into()));
            }
            let windows: Vec<Value> = items
                .windows(size)
                .map(|w| Value::List((w.to_vec()).into()))
                .collect();
            Ok(Value::List((windows).into()))
        }
        "frequencies" => {
            let items = match args.into_iter().next().unwrap() {
                Value::List(l) => l,
                Value::Table(t) => (table_to_records(&t)).into(),
                Value::Stream(s) => {
                    let mut v = Vec::new();
                    while let Some(item) = s.next_checked()? {
                        v.push(item);
                        if v.len() == 1_000_001 {
                            eprintln!(
                                "{} frequencies() is consuming a large stream into memory.",
                                bl_core::term::warning_label()
                            );
                            eprintln!(
                                "  Tip: Use head(n) before frequencies() to limit memory usage."
                            );
                        }
                    }
                    (v).into()
                }
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "frequencies() requires List or Stream, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let mut counts: RecordMap = RecordMap::new();
            for item in items.iter() {
                let key = format!("{}", item);
                let entry = counts.entry(key).or_insert(Value::Int(0));
                if let Value::Int(n) = entry {
                    *n += 1;
                }
            }
            Ok(Value::Record((counts).into()))
        }
        "repeat" => match (&args[0], &args[1]) {
            (Value::Str(s), Value::Int(n)) => {
                let n = usize::try_from((*n).max(0)).unwrap_or(usize::MAX);
                let total = s.len().saturating_mul(n);
                bl_core::memory::ensure(total, "repeat()")?;
                Ok(Value::Str(s.repeat(n)))
            }
            (Value::List(l), Value::Int(n)) => {
                let n = usize::try_from((*n).max(0)).unwrap_or(usize::MAX);
                let total = l.len().saturating_mul(n);
                bl_core::memory::ensure(
                    total.saturating_mul(std::mem::size_of::<Value>()),
                    &format!("repeat() to {total} items"),
                )?;
                let mut result = Vec::with_capacity(total);
                for _ in 0..n {
                    result.extend(l.iter().cloned());
                }
                Ok(Value::List((result).into()))
            }
            (other, _) => Err(BioLangError::type_error(
                format!(
                    "repeat() requires String or List as first argument, got {}",
                    other.type_of()
                ),
                None,
            )),
        },
        "col" => {
            let table = match &args[0] {
                Value::Table(t) => t,
                other => {
                    return Err(BioLangError::type_error(
                        format!("col() requires Table, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let col_name = match &args[1] {
                Value::Str(s) => s.as_str(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("col() requires String column name, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let col_idx = table
                .columns
                .iter()
                .position(|c| c == col_name)
                .ok_or_else(|| {
                    BioLangError::runtime(
                        ErrorKind::NameError,
                        format!("col(): column '{}' not found", col_name),
                        None,
                    )
                })?;
            let values: Vec<Value> = table.rows.iter().map(|row| row[col_idx].clone()).collect();
            Ok(Value::List((values).into()))
        }
        "jaccard" => {
            let set_a: std::collections::HashSet<String> = match &args[0] {
                Value::List(l) => l.iter().map(|v| format!("{v}")).collect(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("jaccard() requires List, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let set_b: std::collections::HashSet<String> = match &args[1] {
                Value::List(l) => l.iter().map(|v| format!("{v}")).collect(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("jaccard() requires List, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let intersection = set_a.intersection(&set_b).count() as f64;
            let union = set_a.union(&set_b).count() as f64;
            if union == 0.0 {
                Ok(Value::Float(0.0))
            } else {
                Ok(Value::Float(intersection / union))
            }
        }
        "slice" => {
            let items = match &args[0] {
                Value::List(l) => l,
                Value::Str(s) => {
                    // Positions count characters, not bytes, so an index can
                    // never land inside a character such as "É".
                    let length = s.chars().count();
                    let start = bl_core::bio_rows::whole_number(&args[1], "slice")?;
                    let end = if args.len() > 2 {
                        bl_core::bio_rows::whole_number(&args[2], "slice")?
                    } else {
                        length
                    };
                    let end = end.min(length);
                    let start = start.min(end);
                    return Ok(Value::Str(s.chars().skip(start).take(end - start).collect()));
                }
                Value::DNA(seq) | Value::RNA(seq) | Value::Protein(seq) => {
                    let start = bl_core::bio_rows::whole_number(&args[1], "slice")?;
                    let end = if args.len() > 2 {
                        bl_core::bio_rows::whole_number(&args[2], "slice")?
                    } else {
                        seq.data.len()
                    };
                    let end = end.min(seq.data.len());
                    let start = start.min(end);
                    let sliced = bl_core::value::BioSequence {
                        data: seq.data[start..end].to_string(),
                    };
                    return Ok(match &args[0] {
                        Value::DNA(_) => Value::DNA(sliced),
                        Value::RNA(_) => Value::RNA(sliced),
                        Value::Protein(_) => Value::Protein(sliced),
                        _ => unreachable!(),
                    });
                }
                Value::Table(_) => {
                    return crate::table_ops::call_table_builtin("slice", args);
                }
                other => {
                    return Err(BioLangError::type_error(
                        format!(
                            "slice() requires List, Str, Table, or bio sequence, got {}",
                            other.type_of()
                        ),
                        None,
                    ))
                }
            };
            let start = bl_core::bio_rows::whole_number(&args[1], "slice")?;
            let end = if args.len() > 2 {
                bl_core::bio_rows::whole_number(&args[2], "slice")?
            } else {
                items.len()
            };
            let end = end.min(items.len());
            let start = start.min(end);
            Ok(Value::List((items[start..end].to_vec()).into()))
        }
        // ── Dual-dispatch: List vs Table ─────────────────────────
        "cumsum" => match &args[0] {
            Value::Table(_) => crate::table_ops::call_table_builtin("cumsum", args),
            _ => crate::stats::call_stats_builtin("cumsum", args),
        },
        "sample" => match &args[0] {
            Value::Table(_) => crate::table_ops::call_table_builtin("sample", args),
            _ => crate::stats::call_stats_builtin("sample", args),
        },
        "pca" => match args.first() {
            Some(Value::Matrix(_)) => crate::matrix::call_matrix_builtin("pca", args),
            _ => crate::stats::call_stats_builtin("pca", args),
        },
        "rank" => match (args.first(), args.len()) {
            (Some(Value::Matrix(_)), 1) => crate::matrix::call_matrix_builtin("rank", args),
            (Some(Value::Table(_)), 2 | 3) => crate::table_ops::call_table_builtin("rank", args),
            (Some(Value::Matrix(_)), _) => Err(BioLangError::runtime(
                ErrorKind::ArityError,
                "rank(Matrix) expects one argument",
                None,
            )),
            (Some(Value::Table(_)), _) => Err(BioLangError::runtime(
                ErrorKind::ArityError,
                "rank(Table, column, {by}?) expects two or three arguments",
                None,
            )),
            _ => Err(BioLangError::type_error(
                "rank() requires a Matrix or Table",
                None,
            )),
        },
        "trim_quality" => match args.first() {
            Some(Value::Quality(_) | Value::Record(_) | Value::Table(_)) if args.len() == 2 => {
                crate::stats::call_stats_builtin("trim_quality", args)
            }
            // Two arguments: a FASTQ record's quality string and a threshold.
            // The file form takes three (input, output, threshold).
            Some(Value::Str(_)) if args.len() == 2 => {
                crate::stats::call_stats_builtin("trim_quality", args)
            }
            #[cfg(feature = "files")]
            Some(Value::Str(_)) => bl_bio::call_bio_builtin("trim_quality", args),
            _ => Err(BioLangError::type_error(
                "trim_quality() requires a quality string, a read or a table of reads and a threshold, \
                 or a FASTQ path, an output path and a threshold",
                None,
            )),
        },
        "concat" => {
            if matches!(args[0], Value::Table(_)) {
                // table_ops concat takes any number of tables.
                return crate::table_ops::call_table_builtin("concat", args);
            }
            // Any number of parts, joined left to right: concat([1],[2],[3])
            // dropped everything after the second.
            let mut parts = args.into_iter();
            let mut joined = parts.next().unwrap_or(Value::Nil);
            for part in parts {
                joined = concat_two(joined, part)?;
            }
            Ok(joined)
        }
        // ── Map/Record operations ────────────────────────────────
        "merge" => match (&args[0], &args[1]) {
            (Value::Map(a), Value::Map(b)) | (Value::Record(a), Value::Record(b)) => {
                let mut result: RecordMap = a.as_ref().clone();
                for (k, v) in b.iter() {
                    result.insert(k.clone(), v.clone());
                }
                if matches!(&args[0], Value::Record(_)) {
                    Ok(Value::Record(result.into()))
                } else {
                    Ok(Value::Map(result.into()))
                }
            }
            _ => Err(BioLangError::type_error(
                "merge() requires two Maps or two Records",
                None,
            )),
        },
        "get" => {
            let path = path_steps(&args[1], "get")?;
            let fallback = args.get(2).cloned().unwrap_or(Value::Nil);
            Ok(follow_path(&args[0], &path).cloned().unwrap_or(fallback))
        }
        "pluck" => {
            let path = path_steps(&args[1], "pluck")?;
            let fallback = args.get(2).cloned().unwrap_or(Value::Nil);
            let Value::List(items) = &args[0] else {
                return Err(BioLangError::type_error(
                    format!("pluck() requires a List, got {}", args[0].type_of()),
                    None,
                ));
            };
            bl_core::memory::ensure(
                items.len().saturating_mul(std::mem::size_of::<Value>()),
                "the plucked list",
            )?;
            Ok(Value::List(
                items
                    .iter()
                    .map(|item| follow_path(item, &path).cloned().unwrap_or_else(|| fallback.clone()))
                    .collect::<Vec<_>>()
                    .into(),
            ))
        }
        "has_key" => match (&args[0], &args[1]) {
            (Value::Map(m), Value::Str(k)) | (Value::Record(m), Value::Str(k)) => {
                Ok(Value::Bool(m.contains_key(k)))
            }
            _ => Err(BioLangError::type_error(
                "has_key() requires (Map/Record, Str)",
                None,
            )),
        },
        "remove_key" => match (&args[0], &args[1]) {
            (Value::Map(m), Value::Str(k)) => {
                let mut result = m.clone();
                Arc::make_mut(&mut result).shift_remove(k);
                Ok(Value::Map(result))
            }
            (Value::Record(m), Value::Str(k)) => {
                let mut result = m.clone();
                Arc::make_mut(&mut result).shift_remove(k);
                Ok(Value::Record(result))
            }
            _ => Err(BioLangError::type_error(
                "remove_key() requires (Map/Record, Str)",
                None,
            )),
        },
        // ── Error handling ───────────────────────────────────────
        "error" => {
            let msg = match &args[0] {
                Value::Str(s) => s.clone(),
                other => format!("{other}"),
            };
            Err(BioLangError::runtime(ErrorKind::Error, msg, None))
        }
        // ── Type predicates ────────────────────────────────────
        "is_nil" => Ok(Value::Bool(matches!(args[0], Value::Nil))),
        "is_int" => Ok(Value::Bool(matches!(args[0], Value::Int(_)))),
        "is_float" => Ok(Value::Bool(matches!(args[0], Value::Float(_)))),
        "is_num" => Ok(Value::Bool(matches!(
            args[0],
            Value::Int(_) | Value::Float(_)
        ))),
        "is_str" => Ok(Value::Bool(matches!(args[0], Value::Str(_)))),
        "is_bool" => Ok(Value::Bool(matches!(args[0], Value::Bool(_)))),
        "is_list" => Ok(Value::Bool(matches!(args[0], Value::List(_)))),
        "is_map" => Ok(Value::Bool(matches!(args[0], Value::Map(_)))),
        "is_record" => Ok(Value::Bool(matches!(args[0], Value::Record(_)))),
        "is_table" => Ok(Value::Bool(matches!(args[0], Value::Table(_)))),
        "is_function" => Ok(Value::Bool(matches!(
            args[0],
            Value::Function(_) | Value::NativeFunction { .. } | Value::PluginFunction(_)
        ))),
        "is_dna" => Ok(Value::Bool(matches!(args[0], Value::DNA(_)))),
        "is_rna" => Ok(Value::Bool(matches!(args[0], Value::RNA(_)))),
        "is_protein" => Ok(Value::Bool(matches!(args[0], Value::Protein(_)))),
        "is_interval" => Ok(Value::Bool(matches!(args[0], Value::Interval(_)))),
        "is_matrix" => Ok(Value::Bool(matches!(args[0], Value::Matrix(_)))),
        "is_stream" => Ok(Value::Bool(matches!(args[0], Value::Stream(_)))),
        "is_range" => Ok(Value::Bool(matches!(args[0], Value::Range { .. }))),
        "is_enum" => Ok(Value::Bool(matches!(args[0], Value::EnumValue(_)))),
        "is_set" => Ok(Value::Bool(matches!(args[0], Value::Set(_)))),
        "is_regex" => Ok(Value::Bool(matches!(args[0], Value::Regex { .. }))),
        "is_future" => Ok(Value::Bool(matches!(args[0], Value::Future(_)))),
        "is_kmer" => Ok(Value::Bool(matches!(args[0], Value::Kmer(_)))),
        "is_sparse" => Ok(Value::Bool(matches!(args[0], Value::SparseMatrix(_)))),
        // ── Set operations ───────────────────────────────────────
        "set" => match &args[0] {
            Value::List(items) => {
                let mut result = Vec::new();
                for item in items.iter() {
                    if !result.contains(item) {
                        bl_core::memory::room(&mut result, "the result")?;
                        result.push(item.clone());
                    }
                }
                Ok(Value::Set(result))
            }
            Value::Set(s) => Ok(Value::Set(s.clone())),
            other => Err(BioLangError::type_error(
                format!("set() requires List or Set, got {}", other.type_of()),
                None,
            )),
        },
        "union" => {
            let (a, b) = require_two_sets(&args)?;
            let mut result = a;
            for item in b {
                if !result.contains(&item) {
                    bl_core::memory::room(&mut result, "the result")?;
                    result.push(item);
                }
            }
            Ok(Value::Set(result))
        }
        "intersection" => {
            let (a, b) = require_two_sets(&args)?;
            let result: Vec<Value> = a.into_iter().filter(|item| b.contains(item)).collect();
            Ok(Value::Set(result))
        }
        "difference" => {
            let (a, b) = require_two_sets(&args)?;
            let result: Vec<Value> = a.into_iter().filter(|item| !b.contains(item)).collect();
            Ok(Value::Set(result))
        }
        "symmetric_difference" => {
            let (a, b) = require_two_sets(&args)?;
            let mut result: Vec<Value> =
                a.iter().filter(|item| !b.contains(item)).cloned().collect();
            for item in &b {
                if !a.contains(item) {
                    bl_core::memory::room(&mut result, "the result")?;
                    result.push(item.clone());
                }
            }
            Ok(Value::Set(result))
        }
        "is_subset" => {
            let (a, b) = require_two_sets(&args)?;
            Ok(Value::Bool(a.iter().all(|item| b.contains(item))))
        }
        "is_superset" => {
            let (a, b) = require_two_sets(&args)?;
            Ok(Value::Bool(b.iter().all(|item| a.contains(item))))
        }
        // ── Async: await_all ─────────────────────────────────────
        "await_all" => {
            let futures = match &args[0] {
                Value::List(l) => l.clone(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("await_all() requires List, got {}", other.type_of()),
                        None,
                    ))
                }
            };
            let results: Vec<Value> = futures
                .iter()
                .cloned()
                .map(|v| match v {
                    Value::Future(ref state) => {
                        let mut guard = state.lock().map_err(|_| {
                            BioLangError::runtime(
                                ErrorKind::TypeError,
                                "future lock poisoned",
                                None,
                            )
                        })?;
                        match &*guard {
                            bl_core::value::FutureState::Resolved(val) => Ok(val.clone()),
                            bl_core::value::FutureState::Pending { .. } => {
                                // For now, futures are resolved on await in interpreter
                                // If still pending, just return Nil
                                *guard = bl_core::value::FutureState::Resolved(Value::Nil);
                                Ok(Value::Nil)
                            }
                        }
                    }
                    other => Ok(other),
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(Value::List((results).into()))
        }
        // ── Decorator builtins ───────────────────────────────────
        // The interpreter wraps the function (see `wrap_function`); a caller
        // with no interpreter, such as compiled code, cannot, and handing the
        // function back unchanged would look as if it had worked.
        "memoize" | "time_it" | "once" => Err(BioLangError::type_error(
            format!("{name}() wraps a function and needs the interpreter; use it outside @compile functions"),
            None,
        )),
        // ── Genomic range queries (F13) ──────────────────────────
        "interval_tree" => builtin_interval_tree(&args),
        "query_overlaps" => builtin_query_overlaps(&args),
        "count_overlaps" => builtin_count_overlaps(&args),
        "bulk_overlaps" => builtin_bulk_overlaps(&args),
        "query_nearest" => builtin_query_nearest(&args),
        "coverage" => {
            // Interval-tree coverage for Record, viz coverage for List
            if matches!(&args[0], Value::List(_)) {
                crate::viz::call_viz_builtin("coverage", args)
            } else {
                builtin_coverage(&args)
            }
        }
        // ── Sequence pattern matching (F14) ──────────────────────
        "motif_find" => builtin_motif_find(&args),
        "motif_count" => builtin_motif_count(&args),
        "consensus" => builtin_consensus(&args),
        "pwm" => builtin_pwm(&args),
        // A matrix from pwm_from_seqs() is a Table; one from pwm() is a List.
        "pwm_scan" if matches!(args.get(1), Some(Value::Table(_))) => {
            crate::motif::call_motif_builtin("pwm_scan", args)
        }
        "pwm_scan" => builtin_pwm_scan(&args),
        // ── Pipeline steps (F15) ─────────────────────────────────
        "pipeline_steps" => builtin_pipeline_steps(&args),
        // F7: help() — show function doc and signature
        "help" => match &args[0] {
            Value::Function(function_) => {
                let bl_core::value::FunctionValue {
                    name,
                    params,
                    doc,
                    is_generator,
                    ..
                } = &**function_;
                let fn_name = name.as_deref().unwrap_or("anonymous");
                let gen_marker = if *is_generator { "*" } else { "" };
                let param_strs: Vec<String> = params
                    .iter()
                    .map(|p| {
                        let rest = if p.rest { "..." } else { "" };
                        let ann = p
                            .type_ann
                            .as_ref()
                            .map(|t| format!(": {}", t.name))
                            .unwrap_or_default();
                        format!("{rest}{}{ann}", p.name)
                    })
                    .collect();
                let sig = format!("fn{gen_marker} {fn_name}({})", param_strs.join(", "));
                let doc_str = doc.as_deref().unwrap_or("(no documentation)");
                Ok(Value::Str(format!("{sig}\n\n{doc_str}")))
            }
            Value::NativeFunction { name, arity } => {
                let arity_str = match arity {
                    Arity::Exact(n) => format!("{n} args"),
                    Arity::AtLeast(n) => format!("{n}+ args"),
                    Arity::Range(a, b) => format!("{a}-{b} args"),
                };
                Ok(Value::Str(format!("<builtin {name}> ({arity_str})")))
            }
            other => Ok(Value::Str(format!("{}: {}", other.type_of(), other))),
        },
        // F11: Unit builtins — return Int (bp count) for composable arithmetic
        "bp" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(*n)),
            Value::Float(f) => Ok(Value::Int(*f as i64)),
            _ => Err(BioLangError::type_error("bp() requires number", None)),
        },
        "kb" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(*n * 1_000)),
            Value::Float(f) => Ok(Value::Int((*f * 1_000.0) as i64)),
            _ => Err(BioLangError::type_error("kb() requires number", None)),
        },
        "mb" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(*n * 1_000_000)),
            Value::Float(f) => Ok(Value::Int((*f * 1_000_000.0) as i64)),
            _ => Err(BioLangError::type_error("mb() requires number", None)),
        },
        "gb" => match &args[0] {
            Value::Int(n) => Ok(Value::Int(*n * 1_000_000_000)),
            Value::Float(f) => Ok(Value::Int((*f * 1_000_000_000.0) as i64)),
            _ => Err(BioLangError::type_error("gb() requires number", None)),
        },
        // F13: PRNG generators for property testing
        "gen_int" => {
            let (min, max) = match args.len() {
                1 => (0, require_int(&args[0], "gen_int")?),
                _ => (
                    require_int(&args[0], "gen_int")?,
                    require_int(&args[1], "gen_int")?,
                ),
            };
            if max < min {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("gen_int(min, max, seed?) needs min <= max, got {min} and {max}"),
                    None,
                ));
            }
            let width = (max as i128 - min as i128 + 1) as u128;
            let draw = match args.get(2) {
                // A seed gives the same number every time: the seed mixed
                // with SplitMix64. It used to wrap negative and land outside
                // [min, max], e.g. gen_int(3, 5, 42) gave 1.
                Some(seed) => {
                    let mut z = (require_int(seed, "gen_int")? as u64)
                        .wrapping_add(0x9E37_79B9_7F4A_7C15);
                    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                    z ^ (z >> 31)
                }
                None => crate::stats::xorshift_next_u64(),
            };
            Ok(Value::Int((min as i128 + (draw as u128 % width) as i128) as i64))
        }
        "gen_float" => {
            let val = (crate::stats::xorshift_next_u64() >> 11) as f64 / (1u64 << 53) as f64;
            Ok(Value::Float(val))
        }
        "gen_str" => {
            let len = if args.is_empty() {
                10
            } else {
                crate::arguments::draws(&args[0], "gen_str")?
            };
            let chars = "abcdefghijklmnopqrstuvwxyz";
            // A draw for every letter: one draw stepped by a constant made
            // every letter after the first follow from it.
            let s: String = (0..len)
                .map(|_| {
                    let idx = (crate::stats::xorshift_next_u64() % chars.len() as u64) as usize;
                    chars.as_bytes()[idx] as char
                })
                .collect();
            Ok(Value::Str(s))
        }
        // GAP 1: Coordinate system builtins
        "coord_bed" => builtin_coord_tag(args, "bed"),
        "coord_vcf" => builtin_coord_tag(args, "vcf"),
        "coord_gff" => builtin_coord_tag(args, "gff"),
        "coord_sam" => builtin_coord_tag(args, "sam"),
        "coord_convert" => builtin_coord_convert(args),
        "coord_system" => builtin_coord_system(args),
        "coord_check" => builtin_coord_check(args),
        "strip_chr" => builtin_strip_chr(args),
        "add_chr" => builtin_add_chr(args),
        "normalize_chrom" => builtin_normalize_chrom(args),
        // GAP 2: K-mer builtins
        "kmer_encode" => builtin_kmer_encode(args),
        "kmer_decode" => builtin_kmer_decode(args),
        "kmer_rc" => builtin_kmer_rc(args),
        "kmer_canonical" => builtin_kmer_canonical(args),
        "kmer_count" => builtin_kmer_count(args),
        "kmer_distinct" => builtin_kmer_distinct(args),
        "kmer_spectrum" => builtin_kmer_spectrum(args),
        "minimizers" => builtin_minimizers(args),
        // GAP 3: Streaming
        "stream_chunks" => builtin_stream_chunks(args),
        "stream_take" => builtin_stream_take(args),
        "stream_skip" => builtin_stream_skip(args),
        // stream_batch is a HOF dispatched in interpreter.rs
        "memory_usage" => builtin_memory_usage(),
        // GAP 6: Typed table columns
        "table_col_types" => builtin_table_col_types(args),
        "table_set_col_type" => builtin_table_set_col_type(args),
        "table_validate" => builtin_table_validate(args),
        "table_schema" => builtin_table_schema(args),
        "table_cast" => builtin_table_cast(args),
        // GAP 7: Pipe fusion (explicit)
        "pipe_fuse" => builtin_pipe_fuse(args),
        // GAP 8: Provenance
        "with_provenance" => builtin_with_provenance(args),
        "provenance" => builtin_provenance(args),
        "provenance_chain" => builtin_provenance_chain(args),
        "checkpoint" => builtin_checkpoint(args),
        "resume_checkpoint" => builtin_resume_checkpoint(args),
        // ── tee/tap/inspect: side-effect pass-through ──────────────
        // These are HOFs dispatched in interpreter.rs; these arms are fallbacks
        "tap" | "inspect" | "group_apply" => Ok(args.into_iter().next().unwrap_or(Value::Nil)),
        // ── Bio type constructors ──────────────────────────────────
        "gene" => builtin_gene(args),
        "variant" => builtin_variant(args),
        "genome" => builtin_genome(args),
        // ── Type predicates ────────────────────────────────────────
        "is_gene" => Ok(Value::Bool(matches!(&args[0], Value::Gene(_)))),
        "is_variant" => Ok(Value::Bool(matches!(&args[0], Value::Variant(_)))),
        "is_genome" => Ok(Value::Bool(matches!(&args[0], Value::Genome(_)))),
        "is_quality" => Ok(Value::Bool(matches!(&args[0], Value::Quality(_)))),
        "is_aligned_read" => Ok(Value::Bool(matches!(&args[0], Value::AlignedRead(_)))),
        "aligned_read" => builtin_aligned_read(args),
        "to_record" => crate::value_fields::builtin_to_record(&args),
        "flagstat" => builtin_flagstat(&args),
        // ── Variant classification builtins ───────────────────────────
        "is_snp" => builtin_variant_predicate(&args, "is_snp"),
        "is_indel" => builtin_variant_predicate(&args, "is_indel"),
        "is_transition" => builtin_variant_predicate(&args, "is_transition"),
        "is_transversion" => builtin_variant_predicate(&args, "is_transversion"),
        "is_het" => builtin_variant_predicate(&args, "is_het"),
        "is_hom_ref" => builtin_variant_predicate(&args, "is_hom_ref"),
        "is_hom_alt" => builtin_variant_predicate(&args, "is_hom_alt"),
        "is_multiallelic" => builtin_variant_predicate(&args, "is_multiallelic"),
        "variant_type" => builtin_variant_type(&args),
        "tstv_ratio" => builtin_tstv_ratio(&args),
        "het_hom_ratio" => builtin_het_hom_ratio(&args),
        "parse_vcf_info" => builtin_parse_vcf_info(&args),
        // Everything else belongs to a module; the table says which.
        _ if module_for(name).is_some() => match module_for(name) {
            Some(module) => (module.call)(name, args),
            None => unreachable!("module_for answered twice differently"),
        },
        #[cfg(feature = "files")]
        _ => {
            // The index goes beside the file as the reader resolves it, which
            // a data directory can put outside the folder writes are confined
            // to. The path the script wrote has been checked; this checks the
            // one that will be written.
            if name == "index_file" {
                if let Some(Value::Str(path)) = args.first() {
                    for destination in bl_bio::region::index_destinations(path)? {
                        crate::policy::check_write_path("index_file()", &destination)?;
                    }
                }
            }
            let result = bl_bio::call_bio_builtin(name, args);
            if result.is_err() {
                let mut err = result.unwrap_err();
                if err.kind == ErrorKind::NameError {
                    if let Some(suggestion) = suggest_builtin(name) {
                        err = err.with_suggestion(format!("did you mean '{suggestion}'?"));
                    }
                }
                Err(err)
            } else {
                result
            }
        }
        #[cfg(not(feature = "files"))]
        _ => {
            let mut err = BioLangError::runtime(
                ErrorKind::NameError,
                format!("unknown function: {name}"),
                None,
            );
            if let Some(suggestion) = suggest_builtin(name) {
                err = err.with_suggestion(format!("did you mean '{suggestion}'?"));
            }
            Err(err)
        }
    }
}

// ── Bio type constructors ─────────────────────────────────────────

fn builtin_gene(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Record(map) | Value::Map(map) => {
            let get_str = |m: &RecordMap, k: &str| -> String {
                m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
            };
            let get_int =
                |m: &RecordMap, k: &str| -> i64 { m.get(k).and_then(|v| v.as_int()).unwrap_or(0) };
            let symbol = get_str(map, "symbol");
            if symbol.is_empty() {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "gene() symbol must not be empty",
                    None,
                ));
            }
            let start = get_int(map, "start");
            let end = get_int(map, "end");
            if end != 0 && end < start {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("gene() end ({end}) must be >= start ({start})"),
                    None,
                ));
            }
            Ok(Value::Gene(std::sync::Arc::new(
                bl_core::value::GeneValue {
                    symbol,
                    gene_id: get_str(map, "gene_id"),
                    chrom: get_str(map, "chrom"),
                    start,
                    end,
                    strand: get_str(map, "strand"),
                    biotype: get_str(map, "biotype"),
                    description: get_str(map, "description"),
                },
            )))
        }
        Value::Str(symbol) => {
            if symbol.is_empty() {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    "gene() symbol must not be empty",
                    None,
                ));
            }
            // Construct a Gene with just a symbol (lookup can be done via ensembl_gene)
            Ok(Value::Gene(std::sync::Arc::new(
                bl_core::value::GeneValue {
                    symbol: symbol.clone(),
                    gene_id: String::new(),
                    chrom: String::new(),
                    start: 0,
                    end: 0,
                    // Not known from a symbol alone; "+" claimed a strand.
                    strand: String::new(),
                    biotype: String::new(),
                    description: String::new(),
                },
            )))
        }
        _ => Err(BioLangError::type_error(
            "gene() requires Record or Str",
            None,
        )),
    }
}

fn builtin_variant(args: Vec<Value>) -> Result<Value> {
    // Positional form: variant("chr7", 55181378, "T", "A")
    if args.len() >= 2 {
        let chrom = match &args[0] {
            Value::Str(s) => s.clone(),
            other => {
                return Err(BioLangError::type_error(
                    format!("variant() chrom must be String, got {}", other.type_of()),
                    None,
                ))
            }
        };
        let pos = match &args[1] {
            Value::Int(n) => *n,
            other => {
                return Err(BioLangError::type_error(
                    format!("variant() pos must be Int, got {}", other.type_of()),
                    None,
                ))
            }
        };
        if pos < 0 {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("variant() pos must be non-negative, got {pos}"),
                None,
            ));
        }
        let ref_allele = if args.len() >= 3 {
            match &args[2] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("variant() ref must be String, got {}", other.type_of()),
                        None,
                    ))
                }
            }
        } else {
            String::new()
        };
        let alt_allele = if args.len() >= 4 {
            match &args[3] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(BioLangError::type_error(
                        format!("variant() alt must be String, got {}", other.type_of()),
                        None,
                    ))
                }
            }
        } else {
            String::new()
        };
        // Validate allele characters (IUPAC DNA + . for missing + * for deletion)
        let valid_allele = |s: &str| {
            s.is_empty()
                || s.chars()
                    .all(|c| "ACGTNRYWSMKBDHVacgtnrywsmkbdhv.*".contains(c))
        };
        if !valid_allele(&ref_allele) {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("variant() ref allele contains invalid characters: {ref_allele}"),
                None,
            ));
        }
        if !valid_allele(&alt_allele) {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("variant() alt allele contains invalid characters: {alt_allele}"),
                None,
            ));
        }
        return Ok(Value::Variant(std::sync::Arc::new(
            bl_core::value::VariantValue {
                chrom,
                pos,
                id: String::new(),
                ref_allele,
                alt_allele,
                // No QUAL given: missing, as `.` in a file.
                quality: None,
                filter: String::new(),
                info: RecordMap::new(),
                genotype: String::new(),
            },
        )));
    }
    // Record form: variant({chrom: "chr7", pos: 55181378, ref: "T", alt: "A", ...})
    match &args[0] {
        Value::Record(map) | Value::Map(map) => {
            let get_str = |m: &RecordMap, k: &str| -> String {
                m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
            };
            let get_int =
                |m: &RecordMap, k: &str| -> i64 { m.get(k).and_then(|v| v.as_int()).unwrap_or(0) };
            let get_float =
                |m: &RecordMap, k: &str| -> Option<f64> { m.get(k).and_then(|v| v.as_float()) };
            let info = map
                .get("info")
                .and_then(|v| match v {
                    Value::Record(m) | Value::Map(m) => Some(m.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            Ok(Value::Variant(std::sync::Arc::new(
                bl_core::value::VariantValue {
                    chrom: get_str(map, "chrom"),
                    pos: get_int(map, "pos"),
                    id: get_str(map, "id"),
                    ref_allele: get_str(map, "ref"),
                    alt_allele: get_str(map, "alt"),
                    quality: get_float(map, "quality").or_else(|| get_float(map, "qual")),
                    filter: get_str(map, "filter"),
                    info: (info).as_ref().clone(),
                    genotype: match get_str(map, "genotype") {
                        gt if gt.is_empty() => get_str(map, "gt"),
                        gt => gt,
                    },
                },
            )))
        }
        _ => Err(BioLangError::type_error(
            "variant() requires Record or positional args (chrom, pos, ref, alt)",
            None,
        )),
    }
}

fn builtin_genome(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Str(name) => match bl_core::bio_core::Genome::from_name(name) {
            Some(g) => Ok(Value::Genome(std::sync::Arc::new(
                bl_core::value::GenomeValue {
                    name: g.name,
                    species: g.species,
                    assembly: g.assembly,
                    chromosomes: g.chromosomes,
                },
            ))),
            None => Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("unknown genome '{name}'. Known: GRCh38, GRCh37, T2T-CHM13, GRCm39"),
                None,
            )),
        },
        Value::Record(map) | Value::Map(map) => {
            let name = map
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("custom")
                .to_string();
            let species = map
                .get("species")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let assembly = map
                .get("assembly")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let chroms = map
                .get("chromosomes")
                .and_then(|v| match v {
                    Value::List(items) => Some(
                        items
                            .iter()
                            .filter_map(|item| match item {
                                Value::Record(m) | Value::Map(m) => {
                                    let n = m.get("name")?.as_str()?.to_string();
                                    let l = m.get("length")?.as_int()?;
                                    Some((n, l))
                                }
                                _ => None,
                            })
                            .collect(),
                    ),
                    _ => None,
                })
                .unwrap_or_default();
            Ok(Value::Genome(std::sync::Arc::new(
                bl_core::value::GenomeValue {
                    name,
                    species,
                    assembly,
                    chromosomes: chroms,
                },
            )))
        }
        _ => Err(BioLangError::type_error(
            "genome() requires Str or Record",
            None,
        )),
    }
}

// ── doctor() ─────────────────────────────────────────────────────

#[cfg(feature = "native")]
fn builtin_doctor() -> Result<Value> {
    let mut checks: Vec<Value> = Vec::new();

    // Helper to push a check row
    let mut add = |category: &str, name: &str, status: &str, value: &str, fix: &str| {
        let mut rec = RecordMap::new();
        rec.insert("category".to_string(), Value::Str(category.to_string()));
        rec.insert("check".to_string(), Value::Str(name.to_string()));
        rec.insert("status".to_string(), Value::Str(status.to_string()));
        rec.insert("value".to_string(), Value::Str(value.to_string()));
        rec.insert("fix".to_string(), Value::Str(fix.to_string()));
        checks.push(Value::Record((rec).into()));
    };

    // ── Container Runtime ────────────────────────────────────
    let runtimes = ["docker", "podman", "singularity", "apptainer"];
    let mut any_runtime = false;
    for rt in &runtimes {
        match std::process::Command::new(rt).arg("--version").output() {
            Ok(output) if output.status.success() => {
                let ver = String::from_utf8_lossy(&output.stdout).trim().to_string();
                add("container", rt, "ok", &ver, "");
                any_runtime = true;
            }
            _ => {}
        }
    }
    if !any_runtime {
        add(
            "container",
            "runtime",
            "missing",
            "none found",
            "install docker, podman, singularity, or apptainer",
        );
    }

    // ── Image Cache Dir ──────────────────────────────────────
    let image_dir_env = std::env::var("BIOLANG_IMAGE_DIR").ok();
    match &image_dir_env {
        Some(dir) => {
            let exists = std::path::Path::new(dir).is_dir();
            add(
                "container",
                "BIOLANG_IMAGE_DIR",
                if exists { "ok" } else { "warn" },
                dir,
                if exists {
                    ""
                } else {
                    "directory does not exist yet (will be created on first pull)"
                },
            );
        }
        None => add(
            "container",
            "BIOLANG_IMAGE_DIR",
            "info",
            "not set (using default ~/.biolang/images/)",
            "set BIOLANG_IMAGE_DIR to customize image storage location",
        ),
    }

    // ── LLM Providers ────────────────────────────────────────
    let llm_vars = [
        ("ANTHROPIC_API_KEY", "Anthropic (Claude)"),
        ("OPENAI_API_KEY", "OpenAI (GPT)"),
        ("OLLAMA_MODEL", "Ollama (local)"),
        ("LLM_BASE_URL", "OpenAI-compatible"),
    ];
    let mut any_llm = false;
    for (var, label) in &llm_vars {
        if let Ok(val) = std::env::var(var) {
            let display = if var.contains("KEY") {
                // Mask API keys — show first 8 chars + ...
                if val.len() > 8 {
                    format!("{}...", &val[..8])
                } else {
                    "****".to_string()
                }
            } else {
                val.clone()
            };
            add("llm", var, "ok", &display, label);
            any_llm = true;
        }
    }
    if !any_llm {
        add(
            "llm",
            "provider",
            "missing",
            "none configured",
            "set ANTHROPIC_API_KEY, OPENAI_API_KEY, OLLAMA_MODEL, or LLM_BASE_URL",
        );
    }

    // ── Optional LLM Overrides ───────────────────────────────
    let llm_overrides = [
        "ANTHROPIC_MODEL",
        "OPENAI_MODEL",
        "OPENAI_BASE_URL",
        "OLLAMA_BASE_URL",
        "LLM_API_KEY",
        "LLM_MODEL",
    ];
    for var in &llm_overrides {
        if let Ok(val) = std::env::var(var) {
            let display = if var.contains("KEY") {
                if val.len() > 8 {
                    format!("{}...", &val[..8])
                } else {
                    "****".to_string()
                }
            } else {
                val
            };
            add("llm", var, "ok", &display, "");
        }
    }

    // ── Bio API Keys ─────────────────────────────────────────
    if let Ok(val) = std::env::var("NCBI_API_KEY") {
        let display = if val.len() > 8 {
            format!("{}...", &val[..8])
        } else {
            "****".to_string()
        };
        add("api", "NCBI_API_KEY", "ok", &display, "10 req/s rate limit");
    } else {
        add(
            "api",
            "NCBI_API_KEY",
            "info",
            "not set",
            "set NCBI_API_KEY for higher rate limits (10/s vs 3/s)",
        );
    }

    if let Ok(val) = std::env::var("COSMIC_API_KEY") {
        let display = if val.len() > 8 {
            format!("{}...", &val[..8])
        } else {
            "****".to_string()
        };
        add("api", "COSMIC_API_KEY", "ok", &display, "");
    } else {
        add(
            "api",
            "COSMIC_API_KEY",
            "info",
            "not set",
            "required for cosmic_gene() — get key from cancer.sanger.ac.uk",
        );
    }

    // ── System Tools ─────────────────────────────────────────
    let tools_to_check = ["git", "curl", "wget"];
    for tool in &tools_to_check {
        match std::process::Command::new(tool).arg("--version").output() {
            Ok(output) if output.status.success() => {
                let ver = String::from_utf8_lossy(&output.stdout);
                let first_line = ver.lines().next().unwrap_or("").trim().to_string();
                add("system", tool, "ok", &first_line, "");
            }
            _ => {
                add("system", tool, "info", "not found", "");
            }
        }
    }

    // ── BioLang Config ───────────────────────────────────────
    if let Ok(path) = std::env::var("BIOLANG_PATH") {
        add("config", "BIOLANG_PATH", "ok", &path, "");
    } else {
        add(
            "config",
            "BIOLANG_PATH",
            "info",
            "not set",
            "set to add custom import search paths",
        );
    }

    // Build as Table for nice display
    let columns = vec![
        "category".to_string(),
        "check".to_string(),
        "status".to_string(),
        "value".to_string(),
        "fix".to_string(),
    ];
    let mut rows = Vec::new();
    for check in &checks {
        if let Value::Record(rec) = check {
            let row: Vec<Value> = columns
                .iter()
                .map(|col| rec.get(col).cloned().unwrap_or(Value::Str(String::new())))
                .collect();
            rows.push(row);
        }
    }

    Ok(Value::Table(Table::new(columns, rows)))
}

/// config() → Record of .biolang/config.yaml settings
/// config(key) → value for that key
#[cfg(feature = "native")]
fn builtin_config(args: Vec<Value>) -> Result<Value> {
    // Look for .biolang/config.yaml in cwd or parent dirs
    let mut dir = std::env::current_dir().unwrap_or_default();
    let config_content = loop {
        let config_path = dir.join(".biolang").join("config.yaml");
        if config_path.exists() {
            break std::fs::read_to_string(&config_path).ok();
        }
        if !dir.pop() {
            break None;
        }
    };

    let record = if let Some(content) = config_content {
        // Parse YAML via serde_json round-trip (we have serde_yaml as toml, use toml for config)
        // Actually parse as TOML or simple key: value lines
        let mut map = RecordMap::new();
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, val)) = line.split_once(':') {
                let key = key.trim().to_string();
                let val = val.trim();
                let value = if val == "true" {
                    Value::Bool(true)
                } else if val == "false" {
                    Value::Bool(false)
                } else if let Ok(n) = val.parse::<i64>() {
                    Value::Int(n)
                } else if let Ok(f) = val.parse::<f64>() {
                    Value::Float(f)
                } else {
                    Value::Str(val.trim_matches('"').trim_matches('\'').to_string())
                };
                map.insert(key, value);
            }
        }
        Value::Record((map).into())
    } else {
        Value::Record(RecordMap::new().into())
    };

    if args.is_empty() {
        Ok(record)
    } else {
        let key = match &args[0] {
            Value::Str(s) => s.clone(),
            other => {
                return Err(BioLangError::type_error(
                    format!("config() key must be Str, got {}", other.type_of()),
                    None,
                ))
            }
        };
        match record {
            Value::Record(map) => Ok(map.get(&key).cloned().unwrap_or(Value::Nil)),
            _ => Ok(Value::Nil),
        }
    }
}

fn json_to_value(json: serde_json::Value) -> Value {
    match json {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::Bool(b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::Str(s),
        serde_json::Value::Array(arr) => Value::List(
            arr.into_iter()
                .map(json_to_value)
                .collect::<Vec<_>>()
                .into(),
        ),
        serde_json::Value::Object(map) => {
            let rec: RecordMap = map
                .into_iter()
                .map(|(k, v)| (k, json_to_value(v)))
                .collect();
            Value::Record((rec).into())
        }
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

/// Convert a Table's rows into a Vec of Record Values.
fn table_to_records(t: &Table) -> Vec<Value> {
    (0..t.rows.len())
        .map(|i| Value::Record((t.row_to_record(i)).into()))
        .collect()
}

fn list_min(items: &[Value]) -> Result<Value> {
    if items.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "min() requires at least one argument",
            None,
        ));
    }
    let mut best = &items[0];
    for item in &items[1..] {
        if val_lt(item, best)? {
            best = item;
        }
    }
    Ok(best.clone())
}

fn list_max(items: &[Value]) -> Result<Value> {
    if items.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "max() requires at least one argument",
            None,
        ));
    }
    let mut best = &items[0];
    for item in &items[1..] {
        if val_lt(best, item)? {
            best = item;
        }
    }
    Ok(best.clone())
}

fn val_lt(a: &Value, b: &Value) -> Result<bool> {
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => Ok(a < b),
        (Value::Float(a), Value::Float(b)) => Ok(a < b),
        (Value::Int(a), Value::Float(b)) => Ok((*a as f64) < *b),
        (Value::Float(a), Value::Int(b)) => Ok(*a < (*b as f64)),
        (Value::Str(a), Value::Str(b)) => Ok(a < b),
        _ => Err(BioLangError::type_error(
            format!("cannot compare {} and {}", a.type_of(), b.type_of()),
            None,
        )),
    }
}

// ── Set helpers ──────────────────────────────────────────────────

fn require_two_sets(args: &[Value]) -> Result<(Vec<Value>, Vec<Value>)> {
    let a = match &args[0] {
        Value::Set(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("requires Set, got {}", other.type_of()),
                None,
            ))
        }
    };
    let b = match &args[1] {
        Value::Set(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("requires Set, got {}", other.type_of()),
                None,
            ))
        }
    };
    Ok((a, b))
}

// ── Genomic range queries (F13) ─────────────────────────────────

/// Build an interval tree from a Table or List with chrom, start, end values.
/// Returns a Record with __type: "interval_tree" and per-chromosome sorted intervals.
fn builtin_interval_tree(args: &[Value]) -> Result<Value> {
    use std::collections::HashMap;

    let table = match &args[0] {
        Value::Table(t) => t.clone(),
        Value::List(items) => {
            let mut rows = Vec::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                match item {
                    Value::Interval(iv) => rows.push(vec![
                        Value::Str(iv.chrom.clone()),
                        Value::Int(iv.start),
                        Value::Int(iv.end),
                        item.clone(),
                    ]),
                    Value::Record(record) => {
                        let chrom = record.get("chrom").cloned().ok_or_else(|| {
                            BioLangError::type_error(
                                format!("interval_tree() item {index} has no 'chrom' field"),
                                None,
                            )
                        })?;
                        let start = record.get("start").cloned().ok_or_else(|| {
                            BioLangError::type_error(
                                format!("interval_tree() item {index} has no 'start' field"),
                                None,
                            )
                        })?;
                        let end = record.get("end").cloned().ok_or_else(|| {
                            BioLangError::type_error(
                                format!("interval_tree() item {index} has no 'end' field"),
                                None,
                            )
                        })?;
                        rows.push(vec![chrom, start, end, item.clone()]);
                    }
                    other => {
                        return Err(BioLangError::type_error(
                            format!(
                                "interval_tree() item {index} must be Interval or Record, got {}",
                                other.type_of()
                            ),
                            None,
                        ))
                    }
                }
            }
            Table::new(
                vec!["chrom".into(), "start".into(), "end".into(), "value".into()],
                rows,
            )
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "interval_tree() requires Table or List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    // Find chrom, start, end column indices
    let chrom_idx = table
        .columns
        .iter()
        .position(|c| c == "chrom" || c == "chr")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "interval_tree() requires 'chrom' column",
                None,
            )
        })?;
    let start_idx = table
        .columns
        .iter()
        .position(|c| c == "start")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "interval_tree() requires 'start' column",
                None,
            )
        })?;
    let end_idx = table
        .columns
        .iter()
        .position(|c| c == "end")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "interval_tree() requires 'end' column",
                None,
            )
        })?;

    // Group intervals by chromosome and sort by start
    let mut chroms: HashMap<String, Vec<(i64, i64, usize)>> = HashMap::new();
    for (row_idx, row) in table.rows.iter().enumerate() {
        let chrom = match row[chrom_idx].as_name() {
            Some(name) => name.into_owned(),
            None => format!("{}", row[chrom_idx]),
        };
        let (Some(start), Some(end)) = (row[start_idx].as_whole(), row[end_idx].as_whole()) else {
            return Err(BioLangError::type_error(
                format!(
                    "interval_tree(): row {} is not an interval: start is {} and end is {}",
                    row_idx + 1,
                    row[start_idx],
                    row[end_idx]
                ),
                None,
            ));
        };
        chroms.entry(chrom).or_default().push((start, end, row_idx));
    }

    // Sort each chromosome's intervals by start
    for intervals in chroms.values_mut() {
        intervals.sort_by_key(|(s, _, _)| *s);
    }

    // Store as Record with parallel arrays per chromosome for fast binary search.
    // { __type: "interval_tree", __table: Table, __chroms: {chr -> {starts: [...], ends: [...], indices: [...]}} }
    let mut tree = RecordMap::new();
    tree.insert(
        "__type".to_string(),
        Value::Str("interval_tree".to_string()),
    );

    let mut chrom_map = RecordMap::new();
    for (chr, intervals) in &chroms {
        let starts: Vec<Value> = intervals.iter().map(|(s, _, _)| Value::Int(*s)).collect();
        let ends: Vec<Value> = intervals.iter().map(|(_, e, _)| Value::Int(*e)).collect();
        let indices: Vec<Value> = intervals
            .iter()
            .map(|(_, _, ri)| Value::Int(*ri as i64))
            .collect();
        let mut chr_rec = RecordMap::new();
        chr_rec.insert("starts".to_string(), Value::List((starts).into()));
        chr_rec.insert("ends".to_string(), Value::List((ends).into()));
        chr_rec.insert("indices".to_string(), Value::List((indices).into()));
        chrom_map.insert(chr.clone(), Value::Record((chr_rec).into()));
    }
    tree.insert("__chroms".to_string(), Value::Record((chrom_map).into()));
    tree.insert("__table".to_string(), Value::Table(table.clone()));
    Ok(Value::Record((tree).into()))
}

/// Extract parallel arrays (starts, ends, indices) from a chromosome record in the interval tree.
fn extract_chr_arrays(chr_rec: &Value) -> Option<(&[Value], &[Value], &[Value])> {
    if let Value::Record(m) = chr_rec {
        let starts = match m.get("starts") {
            Some(Value::List(l)) => l.as_slice(),
            _ => return None,
        };
        let ends = match m.get("ends") {
            Some(Value::List(l)) => l.as_slice(),
            _ => return None,
        };
        let indices = match m.get("indices") {
            Some(Value::List(l)) => l.as_slice(),
            _ => return None,
        };
        Some((starts, ends, indices))
    } else {
        None
    }
}

/// Extract tree components: table, chrom_data record.
fn extract_tree_parts(tree: &RecordMap) -> Result<(&Table, &RecordMap)> {
    let table = match tree.get("__table") {
        Some(Value::Table(t)) => t,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "invalid interval_tree",
                None,
            ))
        }
    };
    let chrom_data = match tree.get("__chroms") {
        Some(Value::Record(m)) => m,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "invalid interval_tree",
                None,
            ))
        }
    };
    Ok((table, chrom_data))
}

/// Query overlapping intervals from an interval tree.
fn builtin_query_overlaps(args: &[Value]) -> Result<Value> {
    let tree = match &args[0] {
        Value::Record(m) => m,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "query_overlaps() requires interval_tree Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let chrom = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "query_overlaps() chrom requires Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let q_start = require_int(&args[2], "query_overlaps")?;
    let q_end = require_int(&args[3], "query_overlaps")?;

    let (table, chrom_data) = extract_tree_parts(tree)?;
    let chr_rec = match chrom_data.get(chrom) {
        Some(v) => v,
        _ => return Ok(Value::Table(Table::new(table.columns.clone(), vec![]))),
    };
    let (starts, ends, indices) = match extract_chr_arrays(chr_rec) {
        Some(v) => v,
        None => return Ok(Value::Table(Table::new(table.columns.clone(), vec![]))),
    };

    // Binary search: starts sorted. Find cutoff where start >= q_end.
    let cutoff = starts.partition_point(|v| {
        if let Value::Int(n) = v {
            *n < q_end
        } else {
            true
        }
    });
    let mut result_rows = Vec::new();
    for i in 0..cutoff {
        let end = match &ends[i] {
            Value::Int(n) => *n,
            _ => continue,
        };
        if end > q_start {
            let row_idx = match &indices[i] {
                Value::Int(n) => *n as usize,
                _ => continue,
            };
            if let Some(row) = table.rows.get(row_idx) {
                result_rows.push(row.clone());
            }
        }
    }
    Ok(Value::Table(Table::new(table.columns.clone(), result_rows)))
}

/// Count overlapping intervals without building result Table.
fn builtin_count_overlaps(args: &[Value]) -> Result<Value> {
    let tree = match &args[0] {
        Value::Record(m) => m,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "count_overlaps() requires interval_tree Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let chrom = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "count_overlaps() chrom requires Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let q_start = require_int(&args[2], "count_overlaps")?;
    let q_end = require_int(&args[3], "count_overlaps")?;

    let (_, chrom_data) = extract_tree_parts(tree)?;
    let chr_rec = match chrom_data.get(chrom) {
        Some(v) => v,
        _ => return Ok(Value::Int(0)),
    };
    let (starts, ends, _) = match extract_chr_arrays(chr_rec) {
        Some(v) => v,
        None => return Ok(Value::Int(0)),
    };

    let cutoff = starts.partition_point(|v| {
        if let Value::Int(n) = v {
            *n < q_end
        } else {
            true
        }
    });
    let mut count: i64 = 0;
    for i in 0..cutoff {
        if let Value::Int(end) = &ends[i] {
            if *end > q_start {
                count += 1;
            }
        }
    }
    Ok(Value::Int(count))
}

/// Bulk overlap counting: count total overlaps between an interval tree and a query Table.
/// Returns total overlap count as Int. Avoids per-query interpreter dispatch overhead.
fn builtin_bulk_overlaps(args: &[Value]) -> Result<Value> {
    let tree = match &args[0] {
        Value::Record(m) => m,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "bulk_overlaps() requires interval_tree Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let queries = match &args[1] {
        Value::Table(t) => t,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "bulk_overlaps() requires Table as second argument, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let (_, chrom_data) = extract_tree_parts(tree)?;

    // Find chrom, start, end columns in queries table
    let q_chrom_idx = queries
        .columns
        .iter()
        .position(|c| c == "chrom" || c == "chr")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "bulk_overlaps() query table requires 'chrom' column",
                None,
            )
        })?;
    let q_start_idx = queries
        .columns
        .iter()
        .position(|c| c == "start")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "bulk_overlaps() query table requires 'start' column",
                None,
            )
        })?;
    let q_end_idx = queries
        .columns
        .iter()
        .position(|c| c == "end")
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "bulk_overlaps() query table requires 'end' column",
                None,
            )
        })?;

    // `chr1` in the tree and `1` in the queries overlap nothing, silently.
    {
        let tree_names: std::collections::BTreeSet<&str> =
            chrom_data.keys().map(|name| name.as_str()).collect();
        let query_names: std::collections::BTreeSet<&str> = queries
            .rows
            .iter()
            .filter_map(|row| match &row[q_chrom_idx] {
                Value::Str(name) => Some(name.as_str()),
                _ => None,
            })
            .collect();
        if let Some(warning) = bl_core::bio_core::chrom_names::name_mismatch(
            "bulk_overlaps",
            &tree_names,
            &query_names,
        ) {
            bl_core::warnings::warn_once(&warning);
        }
    }

    // Pre-extract native arrays per chromosome for zero-overhead inner loop
    let mut native_chroms: std::collections::HashMap<&str, (Vec<i64>, Vec<i64>)> =
        std::collections::HashMap::new();
    for (chr, chr_rec) in chrom_data {
        if let Some((starts, ends, _)) = extract_chr_arrays(chr_rec) {
            let s: Vec<i64> = starts
                .iter()
                .filter_map(|v| {
                    if let Value::Int(n) = v {
                        Some(*n)
                    } else {
                        None
                    }
                })
                .collect();
            let e: Vec<i64> = ends
                .iter()
                .filter_map(|v| {
                    if let Value::Int(n) = v {
                        Some(*n)
                    } else {
                        None
                    }
                })
                .collect();
            native_chroms.insert(chr.as_str(), (s, e));
        }
    }

    let mut total: i64 = 0;
    for row in queries.rows.iter() {
        let chrom = match &row[q_chrom_idx] {
            Value::Str(s) => s.as_str(),
            _ => continue,
        };
        let q_start = match &row[q_start_idx] {
            Value::Int(n) => *n,
            _ => continue,
        };
        let q_end = match &row[q_end_idx] {
            Value::Int(n) => *n,
            _ => continue,
        };

        if let Some((starts, ends)) = native_chroms.get(chrom) {
            // Binary search: find cutoff where start >= q_end
            let cutoff = starts.partition_point(|s| *s < q_end);
            for i in 0..cutoff {
                if ends[i] > q_start {
                    total += 1;
                }
            }
        }
    }
    Ok(Value::Int(total))
}

/// Query nearest intervals from an interval tree.
fn builtin_query_nearest(args: &[Value]) -> Result<Value> {
    let tree = match &args[0] {
        Value::Record(m) => m,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "query_nearest() requires interval_tree Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let chrom = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "query_nearest() chrom requires Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let pos = require_int(&args[2], "query_nearest")?;
    let k = if args.len() > 3 {
        bl_core::bio_rows::whole_number(&args[3], "query_nearest")?
    } else {
        1
    };

    let (table, chrom_data) = extract_tree_parts(tree)?;
    let chr_rec = match chrom_data.get(chrom) {
        Some(v) => v,
        _ => return Ok(Value::Table(Table::new(table.columns.clone(), vec![]))),
    };
    let (starts, ends, indices) = match extract_chr_arrays(chr_rec) {
        Some(v) => v,
        None => return Ok(Value::Table(Table::new(table.columns.clone(), vec![]))),
    };

    // Binary search for insertion point, then expand outward to find k nearest.
    let insert_pt = starts.partition_point(|v| {
        if let Value::Int(n) = v {
            *n <= pos
        } else {
            true
        }
    });
    let mut scored: Vec<(i64, usize)> = Vec::new();
    // -1 when the query is before every interval: `saturating_sub` gave 0, so
    // the left and right scans both visited row 0 and returned it twice.
    let mut left = insert_pt as isize - 1;
    let mut right = insert_pt;
    let n = starts.len();
    let scan_limit = n.min(k * 4 + 20);
    let mut scanned = 0usize;
    while scanned < scan_limit && (left >= 0 || right < n) {
        if left >= 0 {
            let li = left as usize;
            let start = match &starts[li] {
                Value::Int(n) => *n,
                _ => {
                    left -= 1;
                    scanned += 1;
                    continue;
                }
            };
            let end = match &ends[li] {
                Value::Int(n) => *n,
                _ => {
                    left -= 1;
                    scanned += 1;
                    continue;
                }
            };
            let row_idx = match &indices[li] {
                Value::Int(n) => *n as usize,
                _ => {
                    left -= 1;
                    scanned += 1;
                    continue;
                }
            };
            let dist = if pos < start {
                start - pos
            } else if pos > end {
                pos - end
            } else {
                0
            };
            scored.push((dist, row_idx));
            left -= 1;
        }
        if right < n {
            let start = match &starts[right] {
                Value::Int(n) => *n,
                _ => {
                    right += 1;
                    scanned += 1;
                    continue;
                }
            };
            let end = match &ends[right] {
                Value::Int(n) => *n,
                _ => {
                    right += 1;
                    scanned += 1;
                    continue;
                }
            };
            let row_idx = match &indices[right] {
                Value::Int(n) => *n as usize,
                _ => {
                    right += 1;
                    scanned += 1;
                    continue;
                }
            };
            let dist = if pos < start {
                start - pos
            } else if pos > end {
                pos - end
            } else {
                0
            };
            scored.push((dist, row_idx));
            right += 1;
        }
        scanned += 1;
    }
    scored.sort_by_key(|(d, _)| *d);
    let result_rows: Vec<Vec<Value>> = scored
        .into_iter()
        .take(k)
        .filter_map(|(_, ri)| table.rows.get(ri).cloned())
        .collect();
    Ok(Value::Table(Table::new(table.columns.clone(), result_rows)))
}

/// Calculate coverage depth from an interval tree.
fn builtin_coverage(args: &[Value]) -> Result<Value> {
    let tree = match &args[0] {
        Value::Record(m) => m,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "coverage() requires interval_tree Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let chrom_data = match tree.get("__chroms") {
        Some(Value::Record(m)) => m,
        _ => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                "invalid interval_tree",
                None,
            ))
        }
    };

    let mut rows = Vec::new();
    for (chr, chr_rec) in chrom_data.iter() {
        if let Some((starts, ends, _)) = extract_chr_arrays(chr_rec) {
            // Sweep line algorithm
            let mut events: Vec<(i64, i32)> = Vec::new();
            for i in 0..starts.len() {
                let start = match &starts[i] {
                    Value::Int(n) => *n,
                    _ => continue,
                };
                let end = match &ends[i] {
                    Value::Int(n) => *n,
                    _ => continue,
                };
                events.push((start, 1));
                events.push((end, -1));
            }
            events.sort_by_key(|(pos, delta)| (*pos, -*delta));

            let mut depth = 0i64;
            let mut prev_pos = 0i64;
            let mut started = false;
            for (pos, delta) in &events {
                if started && *pos != prev_pos && depth > 0 {
                    rows.push(vec![
                        Value::Str(chr.clone()),
                        Value::Int(prev_pos),
                        Value::Int(*pos),
                        Value::Int(depth),
                    ]);
                }
                depth += *delta as i64;
                prev_pos = *pos;
                started = true;
            }
        }
    }
    Ok(Value::Table(Table::new(
        vec!["chrom".into(), "start".into(), "end".into(), "depth".into()],
        rows,
    )))
}

// ── AlignedRead builtins ─────────────────────────────────────────

fn builtin_aligned_read(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Record(map) | Value::Map(map) => {
            let get_str = |m: &RecordMap, k: &str| -> String {
                m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
            };
            let get_int =
                |m: &RecordMap, k: &str| -> i64 { m.get(k).and_then(|v| v.as_int()).unwrap_or(0) };
            let flag = get_int(map, "flag");
            if !(0..=4095).contains(&flag) {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!("aligned_read() flag must be 0-4095, got {flag}"),
                    None,
                ));
            }
            let seq = get_str(map, "seq");
            // SAM writes "*" for a read with no base qualities: none, as "".
            let qual = match get_str(map, "qual") {
                star if star == "*" => String::new(),
                qual => qual,
            };
            if !seq.is_empty() && !qual.is_empty() && seq.len() != qual.len() {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!(
                        "aligned_read() seq length ({}) must match qual length ({})",
                        seq.len(),
                        qual.len()
                    ),
                    None,
                ));
            }
            Ok(Value::AlignedRead(std::sync::Arc::new(
                bl_core::bio_core::AlignedRead {
                    qname: get_str(map, "qname"),
                    flag: flag as u16,
                    rname: get_str(map, "rname"),
                    pos: get_int(map, "pos"),
                    mapq: get_int(map, "mapq") as u8,
                    cigar: get_str(map, "cigar"),
                    rnext: get_str(map, "rnext"),
                    pnext: get_int(map, "pnext"),
                    tlen: get_int(map, "tlen"),
                    seq,
                    qual,
                },
            )))
        }
        _ => Err(BioLangError::type_error(
            "aligned_read() requires Record",
            None,
        )),
    }
}

/// The SAM FLAG of one alignment: an AlignedRead, or a record (a row of
/// `read_sam`, a record streamed by `sam`) with an Int `flag` field.
fn flagstat_flag(item: &Value) -> Result<u16> {
    let flag = match item {
        Value::AlignedRead(r) => return Ok(r.flag),
        Value::Record(map) | Value::Map(map) => map.get("flag").and_then(|v| v.as_int()),
        _ => None,
    };
    flag.map(|f| f as u16).ok_or_else(|| {
        BioLangError::type_error(
            format!(
                "flagstat() requires AlignedRead values or records with an Int `flag`, got {}",
                item.type_of()
            ),
            None,
        )
    })
}

/// Counts as `samtools flagstat` makes them. Every record counts towards
/// total, mapped, duplicates, secondary and supplementary; the pair counts
/// (paired, proper_pair, read1, read2) are over primary records only, since a
/// secondary or supplementary alignment is a second line for a read already
/// counted.
fn builtin_flagstat(args: &[Value]) -> Result<Value> {
    let flags: Vec<u16> = match &args[0] {
        Value::List(items) => items.iter().map(flagstat_flag).collect::<Result<_>>()?,
        Value::Table(table) => {
            let Some(col) = table.col_index("flag") else {
                return Err(BioLangError::type_error(
                    "flagstat() table needs a `flag` column",
                    None,
                ));
            };
            table
                .rows
                .iter()
                .map(|row| {
                    row.get(col)
                        .and_then(|v| v.as_int())
                        .map(|f| f as u16)
                        .ok_or_else(|| {
                            BioLangError::type_error(
                                "flagstat() `flag` column must hold Int values",
                                None,
                            )
                        })
                })
                .collect::<Result<_>>()?
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "flagstat() requires a List of AlignedRead or a SAM table, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let mut total = 0i64;
    let mut primary = 0i64;
    let mut mapped = 0i64;
    let mut primary_mapped = 0i64;
    let mut paired = 0i64;
    let mut proper_pair = 0i64;
    let mut duplicates = 0i64;
    let mut secondary = 0i64;
    let mut supplementary = 0i64;
    let mut read1 = 0i64;
    let mut read2 = 0i64;
    for flag in flags {
        let has = |bit: u16| flag & bit != 0;
        let is_mapped = !has(0x4);
        let is_primary = !has(0x100) && !has(0x800);
        total += 1;
        if is_mapped {
            mapped += 1;
        }
        if has(0x400) {
            duplicates += 1;
        }
        if has(0x100) {
            secondary += 1;
        }
        if has(0x800) {
            supplementary += 1;
        }
        if !is_primary {
            continue;
        }
        primary += 1;
        if is_mapped {
            primary_mapped += 1;
        }
        if has(0x1) {
            paired += 1;
            if has(0x2) {
                proper_pair += 1;
            }
            if has(0x40) {
                read1 += 1;
            }
            if has(0x80) {
                read2 += 1;
            }
        }
    }
    let mut rec = RecordMap::new();
    rec.insert("total".to_string(), Value::Int(total));
    rec.insert("primary".to_string(), Value::Int(primary));
    rec.insert("mapped".to_string(), Value::Int(mapped));
    rec.insert("primary_mapped".to_string(), Value::Int(primary_mapped));
    rec.insert("paired".to_string(), Value::Int(paired));
    rec.insert("proper_pair".to_string(), Value::Int(proper_pair));
    rec.insert("duplicates".to_string(), Value::Int(duplicates));
    rec.insert("secondary".to_string(), Value::Int(secondary));
    rec.insert("supplementary".to_string(), Value::Int(supplementary));
    rec.insert("read1".to_string(), Value::Int(read1));
    rec.insert("read2".to_string(), Value::Int(read2));
    if total > 0 {
        rec.insert(
            "mapped_pct".to_string(),
            Value::Float(mapped as f64 / total as f64 * 100.0),
        );
        rec.insert(
            "duplicate_pct".to_string(),
            Value::Float(duplicates as f64 / total as f64 * 100.0),
        );
    }
    Ok(Value::Record((rec).into()))
}

// ── Variant classification builtins ──────────────────────────────

fn extract_variant_fields(v: &Value) -> Option<(&str, &str)> {
    match v {
        Value::Variant(variant_) => {
            let bl_core::value::VariantValue {
                ref_allele,
                alt_allele,
                ..
            } = &**variant_;
            Some((ref_allele.as_str(), alt_allele.as_str()))
        }
        _ => None,
    }
}

fn builtin_variant_predicate(args: &[Value], op: &str) -> Result<Value> {
    let (ref_allele, alt_allele) = match extract_variant_fields(&args[0]) {
        Some(pair) => pair,
        None => {
            return Err(BioLangError::type_error(
                format!("{op}() requires Variant, got {}", args[0].type_of()),
                None,
            ))
        }
    };
    let result = match op {
        "is_snp" => {
            bl_core::bio_core::vcf_ops::classify_variant(
                ref_allele,
                alt_allele.split(',').next().unwrap_or(""),
            ) == bl_core::bio_core::VariantType::Snp
        }
        "is_indel" => {
            bl_core::bio_core::vcf_ops::classify_variant(
                ref_allele,
                alt_allele.split(',').next().unwrap_or(""),
            ) == bl_core::bio_core::VariantType::Indel
        }
        "is_transition" => {
            let first_alt = alt_allele.split(',').next().unwrap_or("");
            bl_core::bio_core::vcf_ops::classify_variant(ref_allele, first_alt)
                == bl_core::bio_core::VariantType::Snp
                && bl_core::bio_core::vcf_ops::is_transition(ref_allele, first_alt)
        }
        "is_transversion" => {
            let first_alt = alt_allele.split(',').next().unwrap_or("");
            bl_core::bio_core::vcf_ops::classify_variant(ref_allele, first_alt)
                == bl_core::bio_core::VariantType::Snp
                && !bl_core::bio_core::vcf_ops::is_transition(ref_allele, first_alt)
        }
        "is_multiallelic" => alt_allele.contains(','),
        "is_het" | "is_hom_ref" | "is_hom_alt" => match &args[0] {
            Value::Variant(variant) => {
                use bl_core::value::Zygosity;
                let want = match op {
                    "is_het" => Zygosity::Het,
                    "is_hom_ref" => Zygosity::HomRef,
                    _ => Zygosity::HomAlt,
                };
                variant.zygosity() == Some(want)
            }
            _ => false,
        },
        _ => false,
    };
    Ok(Value::Bool(result))
}

fn builtin_variant_type(args: &[Value]) -> Result<Value> {
    let (ref_allele, alt_allele) = match extract_variant_fields(&args[0]) {
        Some(pair) => pair,
        None => {
            return Err(BioLangError::type_error(
                format!("variant_type() requires Variant, got {}", args[0].type_of()),
                None,
            ))
        }
    };
    let first_alt = alt_allele.split(',').next().unwrap_or("");
    let vt = bl_core::bio_core::vcf_ops::classify_variant(ref_allele, first_alt);
    let name = match vt {
        bl_core::bio_core::VariantType::Snp => "Snp",
        bl_core::bio_core::VariantType::Indel => "Indel",
        bl_core::bio_core::VariantType::Mnp => "Mnp",
        bl_core::bio_core::VariantType::Other => "Other",
    };
    Ok(Value::Str(name.to_string()))
}

fn builtin_tstv_ratio(args: &[Value]) -> Result<Value> {
    let refuse = |got: String| {
        BioLangError::type_error(
            format!("tstv_ratio() requires a List of Variants or a VCF Table, got {got}"),
            None,
        )
    };
    let alleles: Vec<(&str, &str)> = match &args[0] {
        Value::List(items) => items
            .iter()
            .filter_map(|item| match item {
                Value::Variant(v) => Some((v.ref_allele.as_str(), v.alt_allele.as_str())),
                _ => None,
            })
            .collect(),
        Value::Table(table) => {
            let (Some(reference), Some(alt)) = (table.vcf_col("ref"), table.vcf_col("alt")) else {
                return Err(refuse("a Table without ref and alt columns".to_string()));
            };
            table
                .rows
                .iter()
                .filter_map(|row| Some((row[reference].as_str()?, row[alt].as_str()?)))
                .collect()
        }
        other => return Err(refuse(other.type_of().to_string())),
    };
    let mut transitions = 0u64;
    let mut transversions = 0u64;
    for (ref_allele, alt_allele) in alleles {
        for alt in alt_allele.split(',') {
            if bl_core::bio_core::vcf_ops::classify_variant(ref_allele, alt)
                == bl_core::bio_core::VariantType::Snp
            {
                if bl_core::bio_core::vcf_ops::is_transition(ref_allele, alt) {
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

fn builtin_het_hom_ratio(args: &[Value]) -> Result<Value> {
    use bl_core::value::{zygosity, Zygosity};
    let zygosities: Vec<Option<Zygosity>> = match &args[0] {
        Value::List(items) => items
            .iter()
            .map(|item| match item {
                Value::Variant(variant) => variant.zygosity(),
                _ => None,
            })
            .collect(),
        // A table from to_table(read_vcf(...)) has a genotype column; one
        // read as plain text has FORMAT followed by the sample columns.
        Value::Table(t) => {
            let text = |v: &Value| v.as_str().unwrap_or("").to_string();
            if let Some(gt) = t.col_index("genotype").or_else(|| t.col_index("gt")) {
                t.rows.iter().map(|row| zygosity(&text(&row[gt]))).collect()
            } else if let Some(format) = t.col_index("format").or_else(|| t.col_index("FORMAT")) {
                if format + 1 >= t.columns.len() {
                    return Err(BioLangError::type_error(
                        "het_hom_ratio(): the table has a FORMAT column but no sample column after it",
                        None,
                    ));
                }
                t.rows
                    .iter()
                    .map(|row| {
                        zygosity(&bl_core::value::sample_genotype(
                            &text(&row[format]),
                            &text(&row[format + 1]),
                        ))
                    })
                    .collect()
            } else {
                return Err(BioLangError::type_error(
                    "het_hom_ratio(): the table needs a genotype column, or FORMAT and a sample column",
                    None,
                ));
            }
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "het_hom_ratio() requires a List of Variants or a Table, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let het = zygosities
        .iter()
        .filter(|z| **z == Some(Zygosity::Het))
        .count();
    let hom = zygosities
        .iter()
        .filter(|z| **z == Some(Zygosity::HomAlt))
        .count();
    let ratio = if hom > 0 {
        het as f64 / hom as f64
    } else {
        0.0
    };
    Ok(Value::Float(ratio))
}

fn builtin_parse_vcf_info(args: &[Value]) -> Result<Value> {
    let info_str = match &args[0] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("parse_vcf_info() requires Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    if info_str == "." || info_str.is_empty() {
        return Ok(Value::Record(RecordMap::new().into()));
    }
    let mut rec = RecordMap::new();
    for part in info_str.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((key, val)) = part.split_once('=') {
            if val.contains(',') {
                // Multi-value: parse each element
                let items: Vec<Value> = val
                    .split(',')
                    .map(|v| {
                        if let Ok(n) = v.parse::<i64>() {
                            Value::Int(n)
                        } else if let Ok(f) = v.parse::<f64>() {
                            Value::Float(f)
                        } else {
                            Value::Str(v.to_string())
                        }
                    })
                    .collect();
                rec.insert(key.to_string(), Value::List((items).into()));
            } else if let Ok(n) = val.parse::<i64>() {
                rec.insert(key.to_string(), Value::Int(n));
            } else if let Ok(f) = val.parse::<f64>() {
                rec.insert(key.to_string(), Value::Float(f));
            } else {
                rec.insert(key.to_string(), Value::Str(val.to_string()));
            }
        } else {
            // Flag field (e.g., "PASS")
            rec.insert(part.to_string(), Value::Bool(true));
        }
    }
    Ok(Value::Record((rec).into()))
}

// ── Sequence pattern matching (F14) ─────────────────────────────

/// Convert IUPAC ambiguity code to regex character class.
fn iupac_to_regex(c: char) -> &'static str {
    match c.to_ascii_uppercase() {
        'A' => "A",
        'T' => "T",
        'C' => "C",
        'G' => "G",
        'U' => "U",
        'R' => "[AG]",
        'Y' => "[CT]",
        'W' => "[AT]",
        'S' => "[GC]",
        'M' => "[AC]",
        'K' => "[GT]",
        'B' => "[CGT]",
        'D' => "[AGT]",
        'H' => "[ACT]",
        'V' => "[ACG]",
        'N' => "[ACGT]",
        _ => ".",
    }
}

fn iupac_pattern_to_regex(pattern: &str) -> String {
    pattern
        .chars()
        .map(|c| iupac_to_regex(c).to_string())
        .collect()
}

fn builtin_motif_find(args: &[Value]) -> Result<Value> {
    let seq = match &args[0] {
        Value::DNA(s) | Value::RNA(s) => &s.data,
        Value::Str(s) => s,
        other => {
            return Err(BioLangError::type_error(
                format!("motif_find() requires DNA/RNA/Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let pattern = match &args[1] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("motif_find() pattern requires Str, got {}", other.type_of()),
                None,
            ))
        }
    };

    let regex_pat = iupac_pattern_to_regex(&pattern);
    let re = regex::Regex::new(&format!("(?i){regex_pat}")).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("motif_find() invalid pattern: {e}"),
            None,
        )
    })?;

    let results: Vec<Value> = overlapping_matches(&re, seq)
        .into_iter()
        .map(|m| {
            let mut rec = RecordMap::new();
            rec.insert("start".to_string(), Value::Int(m.start() as i64));
            rec.insert("end".to_string(), Value::Int(m.end() as i64));
            rec.insert("match".to_string(), Value::Str(m.as_str().to_string()));
            Value::Record((rec).into())
        })
        .collect();
    Ok(Value::List((results).into()))
}

/// Every match of a motif, including ones that overlap: "AA" occurs three
/// times in "AAAA". `find_iter` resumes after each match and so skipped
/// overlapping ones, which made `motif_count` disagree with `find_motif`,
/// Biostrings' `countPattern` and BioPython's `nt_search`.
fn overlapping_matches<'h>(re: &regex::Regex, seq: &'h str) -> Vec<regex::Match<'h>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at <= seq.len() {
        let Some(m) = re.find_at(seq, at) else { break };
        found.push(m);
        // Step one character past this match's start, staying on a boundary.
        at = m.start() + seq[m.start()..].chars().next().map_or(1, char::len_utf8);
    }
    found
}

fn builtin_motif_count(args: &[Value]) -> Result<Value> {
    let seq = match &args[0] {
        Value::DNA(s) | Value::RNA(s) => &s.data,
        Value::Str(s) => s,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "motif_count() requires DNA/RNA/Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let pattern = match &args[1] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "motif_count() pattern requires Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let regex_pat = iupac_pattern_to_regex(&pattern);
    let re = regex::Regex::new(&format!("(?i){regex_pat}")).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("motif_count() invalid pattern: {e}"),
            None,
        )
    })?;

    Ok(Value::Int(overlapping_matches(&re, seq).len() as i64))
}

/// The majority letter of each column of aligned sequences: DNA, RNA,
/// protein or text. A gap (`-` or `.`) does not vote; a column of gaps alone
/// gives `-`. On a tie the letter first in alphabetical order wins (A, C, G,
/// T for DNA), as in Biopython's `Bio.motifs` consensus. Letters are counted
/// as given, so RNA gives U and a protein gives amino acids.
fn builtin_consensus(args: &[Value]) -> Result<Value> {
    // An alignment, from msa() or a file, stands for its sequences.
    let given = match &args[0] {
        Value::Record(alignment) => alignment.get("sequences").unwrap_or(&args[0]),
        other => other,
    };
    let sequences: Vec<&str> = match given {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::DNA(s) | Value::RNA(s) | Value::Protein(s) => Ok(s.data.as_str()),
                Value::Str(s) => Ok(s.as_str()),
                other => Err(BioLangError::type_error(
                    format!(
                        "consensus() requires a List of DNA, RNA, Protein or Str, got {}",
                        other.type_of()
                    ),
                    None,
                )),
            })
            .collect::<Result<Vec<_>>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!("consensus() requires List, got {}", other.type_of()),
                None,
            ))
        }
    };

    let max_len = sequences.iter().map(|s| s.len()).max().unwrap_or(0);
    let mut result = String::with_capacity(max_len);
    let mut counts = [0u32; 256];
    for pos in 0..max_len {
        counts.fill(0);
        for seq in &sequences {
            if let Some(&letter) = seq.as_bytes().get(pos) {
                if letter != b'-' && letter != b'.' {
                    counts[letter.to_ascii_uppercase() as usize] += 1;
                }
            }
        }
        // Strictly greater, scanning upwards: the earliest letter keeps a tie.
        let mut best: Option<u8> = None;
        for letter in 0..=255u8 {
            if counts[letter as usize] > best.map_or(0, |b| counts[b as usize]) {
                best = Some(letter);
            }
        }
        result.push(best.map_or('-', char::from));
    }
    Ok(Value::Str(result))
}

fn builtin_pwm(args: &[Value]) -> Result<Value> {
    let sequences: Vec<&str> = match &args[0] {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::DNA(s) | Value::RNA(s) => Ok(s.data.as_str()),
                Value::Str(s) => Ok(s.as_str()),
                other => Err(BioLangError::type_error(
                    format!(
                        "pwm() requires List of DNA/RNA/Str, got {}",
                        other.type_of()
                    ),
                    None,
                )),
            })
            .collect::<Result<Vec<_>>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!("pwm() requires List, got {}", other.type_of()),
                None,
            ))
        }
    };

    if sequences.is_empty() {
        return Ok(Value::List((vec![]).into()));
    }

    let max_len = sequences.iter().map(|s| s.len()).max().unwrap_or(0);
    let n = sequences.len() as f64;
    let mut matrix = Vec::with_capacity(max_len);

    for pos in 0..max_len {
        let mut counts = [0.0f64; 4]; // A, C, G, T
        for seq in &sequences {
            if let Some(base) = seq.as_bytes().get(pos) {
                match base.to_ascii_uppercase() {
                    b'A' => counts[0] += 1.0,
                    b'C' => counts[1] += 1.0,
                    b'G' => counts[2] += 1.0,
                    b'T' | b'U' => counts[3] += 1.0,
                    _ => {}
                }
            }
        }
        let mut rec = RecordMap::new();
        rec.insert("A".to_string(), Value::Float(counts[0] / n));
        rec.insert("C".to_string(), Value::Float(counts[1] / n));
        rec.insert("G".to_string(), Value::Float(counts[2] / n));
        rec.insert("T".to_string(), Value::Float(counts[3] / n));
        matrix.push(Value::Record((rec).into()));
    }
    Ok(Value::List((matrix).into()))
}

fn builtin_pwm_scan(args: &[Value]) -> Result<Value> {
    let seq = match &args[0] {
        Value::DNA(s) | Value::RNA(s) => &s.data,
        Value::Str(s) => s,
        other => {
            return Err(BioLangError::type_error(
                format!("pwm_scan() requires DNA/RNA/Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let pwm = match &args[1] {
        Value::List(l) => l,
        other => {
            return Err(BioLangError::type_error(
                format!("pwm_scan() requires List (PWM), got {}", other.type_of()),
                None,
            ))
        }
    };
    let threshold = crate::arguments::number_or(args.get(2), 0.0, "pwm_scan", "threshold")?;

    let pwm_len = pwm.len();
    if pwm_len == 0 || seq.len() < pwm_len {
        return Ok(Value::List((vec![]).into()));
    }

    // The log-odds of A, C, G and T at each position: log2(share / 0.25).
    let weights = pwm
        .iter()
        .enumerate()
        .map(|(position, shares)| {
            let mut weights = [0.0; 4];
            for (i, base) in ["A", "C", "G", "T"].into_iter().enumerate() {
                let share = match shares {
                    Value::Record(shares) => shares
                        .get(base)
                        .or_else(|| shares.get("U").filter(|_| base == "T")),
                    Value::List(shares) if shares.len() == 4 => shares.get(i),
                    _ => None,
                };
                // A share of 1 may come as a whole number.
                let share = share
                    .and_then(Value::as_float)
                    .filter(|share| share.is_finite() && *share >= 0.0);
                let share = share.ok_or_else(|| {
                    BioLangError::type_error(
                        format!(
                            "pwm_scan(): position {} of the PWM has no share of 0 or more for {base}; each position is a record {{A, C, G, T}}, as pwm() makes",
                            position + 1
                        ),
                        None,
                    )
                })?;
                weights[i] = (share.max(0.001) / 0.25).log2(); // 0.001 stands for 0
            }
            Ok(weights)
        })
        .collect::<Result<Vec<[f64; 4]>>>()?;

    let mut hits = Vec::new();
    let seq_bytes = seq.as_bytes();
    for i in 0..=(seq.len() - pwm_len) {
        let mut score = 0.0f64;
        for (weights, base) in weights.iter().zip(&seq_bytes[i..]) {
            score += match base.to_ascii_uppercase() {
                b'A' => weights[0],
                b'C' => weights[1],
                b'G' => weights[2],
                b'T' | b'U' => weights[3],
                _ => 0.0,
            };
        }
        if score >= threshold {
            let mut rec = RecordMap::new();
            rec.insert("pos".to_string(), Value::Int(i as i64));
            rec.insert("score".to_string(), Value::Float(score));
            hits.push(Value::Record((rec).into()));
        }
    }
    Ok(Value::List((hits).into()))
}

// ── Pipeline steps (F15) ────────────────────────────────────────

fn builtin_pipeline_steps(args: &[Value]) -> Result<Value> {
    // Look up pipeline definition from the value
    match &args[0] {
        Value::Record(m) => {
            // If it's a pipeline record with steps
            if let Some(Value::List(steps)) = m.get("steps") {
                let mut rows = Vec::new();
                for (i, step) in steps.iter().enumerate() {
                    if let Value::Record(s) = step {
                        let name = s
                            .get("name")
                            .map(|v| format!("{v}"))
                            .unwrap_or_else(|| format!("step_{i}"));
                        let plugin = s.get("plugin").map(|v| format!("{v}")).unwrap_or_default();
                        let params = s.get("params").map(|v| format!("{v}")).unwrap_or_default();
                        let depends = s
                            .get("depends_on")
                            .map(|v| format!("{v}"))
                            .unwrap_or_default();
                        rows.push(vec![
                            Value::Int(i as i64),
                            Value::Str(name),
                            Value::Str(plugin),
                            Value::Str(params),
                            Value::Str(depends),
                        ]);
                    }
                }
                Ok(Value::Table(Table::new(
                    vec![
                        "step".into(),
                        "name".into(),
                        "plugin".into(),
                        "params".into(),
                        "depends_on".into(),
                    ],
                    rows,
                )))
            } else {
                Ok(Value::Table(Table::new(
                    vec![
                        "step".into(),
                        "name".into(),
                        "plugin".into(),
                        "params".into(),
                        "depends_on".into(),
                    ],
                    vec![],
                )))
            }
        }
        other => Err(BioLangError::type_error(
            format!(
                "pipeline_steps() requires Record (pipeline), got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

// ── GAP 1: Coordinate system builtins ───────────────────────────

fn builtin_coord_tag(args: Vec<Value>, system: &str) -> Result<Value> {
    match args.into_iter().next().unwrap() {
        Value::Record(mut map) => {
            Arc::make_mut(&mut map)
                .insert("__coord_system".to_string(), Value::Str(system.to_string()));
            Ok(Value::Record(map))
        }
        Value::Interval(iv) => {
            let mut map = RecordMap::new();
            map.insert("chrom".to_string(), Value::Str(iv.chrom.clone()));
            map.insert("start".to_string(), Value::Int(iv.start));
            map.insert("end".to_string(), Value::Int(iv.end));
            map.insert("strand".to_string(), Value::Str(format!("{}", iv.strand)));
            map.insert("__coord_system".to_string(), Value::Str(system.to_string()));
            Ok(Value::Record((map).into()))
        }
        other => Err(BioLangError::type_error(
            format!(
                "coord_{}() requires Record or Interval, got {}",
                system,
                other.type_of()
            ),
            None,
        )),
    }
}

fn builtin_coord_convert(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::CoordSystem;
    let mut rec = match &args[0] {
        Value::Record(map) => map.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("coord_convert() requires Record, got {}", other.type_of()),
                None,
            ))
        }
    };
    let to_system = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "coord_convert() target must be Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let from = rec
        .get("__coord_system")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "unknown".to_string());
    let from_sys = CoordSystem::from_str_lossy(&from);
    let to_sys = CoordSystem::from_str_lossy(to_system);

    // A record with start (and end) is converted as an interval. A VCF-style
    // record with only `pos` is a site: it spans its REF allele (one base
    // when there is no `ref`), so `pos: 1001` in VCF is BED 1000..1001.
    let int_field = |key: &str| rec.get(key).and_then(|v| v.as_int());
    let (start, end) = match (int_field("start"), int_field("end"), int_field("pos")) {
        (Some(start), Some(end), _) => (start, end),
        (Some(start), None, _) => (start, start + if from_sys.is_zero_based() { 1 } else { 0 }),
        (None, _, Some(pos)) => {
            let span = rec
                .get("ref")
                .and_then(|v| v.as_str())
                .map(|r| r.len().max(1) as i64)
                .unwrap_or(1);
            let end = if from_sys.is_zero_based() {
                pos + span
            } else {
                pos + span - 1
            };
            (pos, end)
        }
        _ => {
            return Err(BioLangError::type_error(
                "coord_convert() needs a record with Int `start` and `end`, or `pos`",
                None,
            ))
        }
    };

    let (new_start, new_end) = CoordSystem::convert(from_sys, to_sys, start, end);
    let rec_mut = Arc::make_mut(&mut rec);
    rec_mut.insert("start".to_string(), Value::Int(new_start));
    rec_mut.insert("end".to_string(), Value::Int(new_end));
    rec_mut.insert(
        "__coord_system".to_string(),
        Value::Str(to_system.to_string()),
    );
    Ok(Value::Record(rec))
}

fn builtin_coord_system(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Record(map) => {
            let sys = map
                .get("__coord_system")
                .and_then(|v| v.as_str().map(|s| s.to_string()))
                .unwrap_or_else(|| "unknown".to_string());
            Ok(Value::Str(sys))
        }
        _ => Ok(Value::Str("unknown".to_string())),
    }
}

fn builtin_coord_check(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::CoordSystem;
    let sys_a = match &args[0] {
        Value::Record(map) => map
            .get("__coord_system")
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .unwrap_or_else(|| "unknown".to_string()),
        _ => "unknown".to_string(),
    };
    let sys_b = match &args[1] {
        Value::Record(map) => map
            .get("__coord_system")
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .unwrap_or_else(|| "unknown".to_string()),
        _ => "unknown".to_string(),
    };
    let a = CoordSystem::from_str_lossy(&sys_a);
    let b = CoordSystem::from_str_lossy(&sys_b);
    Ok(Value::Bool(a.is_compatible(&b)))
}

// ── Chromosome name normalization ────────────────────────────────

/// strip_chr("chr1") → "1", strip_chr("chrX") → "X", strip_chr("1") → "1"
fn builtin_strip_chr(args: Vec<Value>) -> Result<Value> {
    // A chromosome read from a file as the number 7.
    let name = args[0].as_name().map(|name| Value::Str(name.into_owned()));
    let name = match name.as_ref().unwrap_or(&args[0]) {
        Value::Str(s) => s.as_str(),
        Value::Interval(iv) => {
            let mut iv = iv.clone();
            iv.chrom = iv
                .chrom
                .strip_prefix("chr")
                .unwrap_or(&iv.chrom)
                .to_string();
            return Ok(Value::Interval(iv));
        }
        Value::Table(table) => return rename_chromosomes(table, "strip_chr", builtin_strip_chr),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "strip_chr() requires Str, Interval or Table, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let stripped = name.strip_prefix("chr").unwrap_or(name);
    Ok(Value::Str(stripped.to_string()))
}

/// `strip_chr()` or `add_chr()` over a table: a copy with every name in its
/// chromosome column rewritten. The column is the first of `chrom`, `chr` and
/// `seqid`, which between them cover BED, VCF and GFF tables.
fn rename_chromosomes(
    table: &Table,
    func: &str,
    rename: fn(Vec<Value>) -> Result<Value>,
) -> Result<Value> {
    let Some(column) = ["chrom", "chr", "seqid"]
        .iter()
        .find_map(|name| table.columns.iter().position(|c| c == name))
    else {
        return Err(BioLangError::type_error(
            format!(
                "{func}() needs a table with a chrom, chr or seqid column; this one has: {}",
                table.columns.join(", ")
            ),
            None,
        ));
    };
    let mut renamed = table.clone();
    for row in renamed.rows_mut().iter_mut() {
        if let Some(name) = row[column].as_name() {
            row[column] = rename(vec![Value::Str(name.into_owned())])?;
        }
    }
    Ok(Value::Table(renamed))
}

/// add_chr("1") → "chr1", add_chr("X") → "chrX", add_chr("chr1") → "chr1" (idempotent)
fn builtin_add_chr(args: Vec<Value>) -> Result<Value> {
    // A chromosome read from a file as the number 7.
    let name = args[0].as_name().map(|name| Value::Str(name.into_owned()));
    let name = match name.as_ref().unwrap_or(&args[0]) {
        Value::Str(s) => s.as_str(),
        Value::Interval(iv) => {
            let mut iv = iv.clone();
            if !iv.chrom.starts_with("chr") {
                iv.chrom = format!("chr{}", iv.chrom);
            }
            return Ok(Value::Interval(iv));
        }
        Value::Table(table) => return rename_chromosomes(table, "add_chr", builtin_add_chr),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "add_chr() requires Str, Interval or Table, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    if name.starts_with("chr") {
        Ok(Value::Str(name.to_string()))
    } else {
        Ok(Value::Str(format!("chr{name}")))
    }
}

/// normalize_chrom("chr1") → "chr1", normalize_chrom("Chr1") → "chr1",
/// normalize_chrom("CHR1") → "chr1", normalize_chrom("MT") → "chrM",
/// normalize_chrom("chrMT") → "chrM"
fn builtin_normalize_chrom(args: Vec<Value>) -> Result<Value> {
    // A chromosome read from a file as the number 7.
    let name = args[0].as_name().map(|name| Value::Str(name.into_owned()));
    let name = match name.as_ref().unwrap_or(&args[0]) {
        Value::Str(s) => s.clone(),
        Value::Interval(iv) => {
            let mut iv = iv.clone();
            iv.chrom = normalize_chrom_str(&iv.chrom);
            return Ok(Value::Interval(iv));
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "normalize_chrom() requires Str or Interval, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    Ok(Value::Str(normalize_chrom_str(&name)))
}

fn normalize_chrom_str(name: &str) -> String {
    // Strip any "chr"/"Chr"/"CHR" prefix, then re-add lowercase "chr"
    let bare = match name.split_at_checked(3) {
        Some((prefix, rest)) if !rest.is_empty() && prefix.eq_ignore_ascii_case("chr") => rest,
        _ => name,
    };
    // Normalize common aliases
    let canonical = match bare {
        "MT" | "Mt" | "mt" => "M",
        _ => bare,
    };
    format!("chr{canonical}")
}

// ── GAP 2: K-mer builtins ───────────────────────────────────────

/// k-mers are packed two bits a base into a u64, so 32 bases is the most.
fn packed_kmer_size(value: &Value, func: &str) -> Result<u8> {
    match value.as_whole() {
        Some(k @ 1..=32) => Ok(k as u8),
        Some(k) => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!("{func}() k must be between 1 and 32, got {k}"),
            None,
        )),
        None => Err(BioLangError::type_error(
            format!("{func}() k must be Int, got {}", value.type_of()),
            None,
        )),
    }
}

fn builtin_kmer_encode(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::Kmer;
    let seq = match &args[0] {
        Value::DNA(s) | Value::RNA(s) => s.data.clone(),
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "kmer_encode() requires DNA/RNA/Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let k = packed_kmer_size(&args[1], "kmer_encode")?;
    if seq.len() == k as usize {
        // Single k-mer
        match Kmer::from_str(&seq, k) {
            Some(km) => Ok(Value::Kmer(km)),
            None => Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("kmer_encode(): invalid sequence for k={k}"),
                None,
            )),
        }
    } else {
        // Extract all k-mers
        let kmers = Kmer::extract_all(&seq, k);
        Ok(Value::List(
            kmers
                .into_iter()
                .map(Value::Kmer)
                .collect::<Vec<_>>()
                .into(),
        ))
    }
}

fn builtin_kmer_decode(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Kmer(km) => Ok(Value::Str(km.decode())),
        other => Err(BioLangError::type_error(
            format!("kmer_decode() requires Kmer, got {}", other.type_of()),
            None,
        )),
    }
}

fn builtin_kmer_rc(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Kmer(km) => Ok(Value::Kmer(km.reverse_complement())),
        other => Err(BioLangError::type_error(
            format!("kmer_rc() requires Kmer, got {}", other.type_of()),
            None,
        )),
    }
}

fn builtin_kmer_canonical(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Kmer(km) => Ok(Value::Kmer(km.canonical())),
        other => Err(BioLangError::type_error(
            format!("kmer_canonical() requires Kmer, got {}", other.type_of()),
            None,
        )),
    }
}

fn extract_seq_str(val: &Value) -> Option<String> {
    match val {
        Value::DNA(s) | Value::RNA(s) => Some(s.data.clone()),
        Value::Str(s) => Some(s.clone()),
        Value::Record(map) => {
            // Extract "seq" field from record (FASTQ stream records)
            map.get("seq").and_then(extract_seq_str)
        }
        _ => None,
    }
}

/// kmer_count counts nucleotide k-mers. Text with a letter that is no
/// nucleotide code, such as a protein's E, F, I, L, P or Q, is an error: each
/// such letter broke the window it was in, so a protein gave an empty table.
/// N and the other ambiguity codes, and gaps, are nucleotide text and still
/// only break windows.
fn check_nucleotide_text(seq: &str) -> Result<()> {
    let is_code = |c: &char| "ACGTUNRYSWKMBDHV-.".contains(c.to_ascii_uppercase());
    match seq.chars().find(|c| !is_code(c)) {
        None => Ok(()),
        Some(c) => Err(BioLangError::type_error(
            format!(
                "kmer_count() counts DNA or RNA k-mers, and the sequence has '{c}', which is not a nucleotide code; a protein's k-mers are not counted"
            ),
            None,
        )),
    }
}

fn builtin_kmer_count(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::Kmer;
    let k = packed_kmer_size(&args[1], "kmer_count")?;

    // Optional 3rd arg: top N (bounded memory mode)
    let top_n = Some(crate::arguments::whole_or(
        args.get(2),
        0,
        "kmer_count",
        "top_n",
    )?)
    .filter(|n| *n > 0);

    // Stream mode: iterate without collecting into memory — fast u64 path
    if let Value::Stream(stream) = &args[0] {
        let mut fast_counts: rustc_hash::FxHashMap<u64, i64> = rustc_hash::FxHashMap::default();
        let mut seq_count = 0usize;
        loop {
            let item = match stream.next_checked()? {
                Some(v) => v,
                None => break,
            };
            if let Some(seq) = extract_seq_str(&item) {
                check_nucleotide_text(&seq)?;
                Kmer::count_into(&seq, k, &mut fast_counts);
            }
            seq_count += 1;
            if seq_count >= 1000
                && seq_count.is_multiple_of(10000)
                && bl_core::term::live_progress()
            {
                eprint!(
                    "\r\x1b[2Kkmer_count: {} sequences, {} unique k-mers...",
                    seq_count,
                    fast_counts.len()
                );
            }
        }
        if seq_count >= 1000 && bl_core::term::live_progress() {
            eprint!("\r\x1b[2K");
        }
        return fast_counts_to_value(fast_counts, k, top_n);
    }

    // Non-stream: collect sequences first
    let seqs: Vec<String> = match &args[0] {
        Value::DNA(s) | Value::RNA(s) => vec![s.data.clone()],
        Value::Str(s) => vec![s.clone()],
        Value::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                match extract_seq_str(item) {
                    Some(s) => out.push(s),
                    None => {
                        // A Record IS an accepted type, but only via its `seq`
                        // field — saying "must be ... Record, got Record" told
                        // the caller nothing. Name the real problem instead.
                        let detail = match item {
                            Value::Record(map) => {
                                let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
                                keys.sort_unstable();
                                format!(
                                    "record has no 'seq' field (found: {})",
                                    if keys.is_empty() {
                                        "no fields".to_string()
                                    } else {
                                        keys.join(", ")
                                    }
                                )
                            }
                            other => format!(
                                "got {}, expected DNA/RNA/Str or a record with a 'seq' field",
                                other.type_of()
                            ),
                        };
                        return Err(BioLangError::type_error(
                            format!("kmer_count() list items: {detail}"),
                            None,
                        ));
                    }
                }
            }
            out
        }
        Value::Table(tbl) => {
            let mut out = Vec::new();
            if let Some(col_idx) = tbl.columns.iter().position(|c| c == "seq") {
                for row in tbl.rows.iter() {
                    if col_idx < row.len() {
                        if let Some(s) = extract_seq_str(&row[col_idx]) {
                            out.push(s);
                        }
                    }
                }
            } else {
                return Err(BioLangError::type_error(
                    "kmer_count() table must have a 'seq' column",
                    None,
                ));
            }
            out
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "kmer_count() requires DNA/RNA/Str/List/Table/Stream, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    for seq in &seqs {
        check_nucleotide_text(seq)?;
    }

    // Fast path: count directly into FxHashMap<u64, i64> (no String allocation per kmer)
    let total = seqs.len();
    let show_progress = total >= 1000 && bl_core::term::live_progress();
    let mut fast_counts: rustc_hash::FxHashMap<u64, i64> = rustc_hash::FxHashMap::default();
    for (i, seq) in seqs.iter().enumerate() {
        if show_progress && (i % 10000 == 0 || i == total - 1) {
            eprint!(
                "\r\x1b[2Kkmer_count: {}/{} sequences ({:.0}%), {} unique k-mers...",
                i + 1,
                total,
                (i + 1) as f64 / total as f64 * 100.0,
                fast_counts.len()
            );
        }
        Kmer::count_into(seq, k, &mut fast_counts);
    }
    if show_progress {
        eprint!("\r\x1b[2K");
    }

    // Convert u64 keys to String only for the final output
    fast_counts_to_value(fast_counts, k, top_n)
}

fn builtin_kmer_distinct(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::Kmer;
    let k = packed_kmer_size(&args[1], "kmer_distinct")?;

    // Stream mode
    if let Value::Stream(stream) = &args[0] {
        let mut fast_counts: rustc_hash::FxHashMap<u64, i64> = rustc_hash::FxHashMap::default();
        let mut seq_count = 0usize;
        loop {
            let item = match stream.next_checked()? {
                Some(v) => v,
                None => break,
            };
            if let Some(seq) = extract_seq_str(&item) {
                Kmer::count_into(&seq, k, &mut fast_counts);
            }
            seq_count += 1;
            if seq_count >= 1000
                && seq_count.is_multiple_of(10000)
                && bl_core::term::live_progress()
            {
                eprint!(
                    "\r\x1b[2Kkmer_distinct: {} sequences, {} unique k-mers...",
                    seq_count,
                    fast_counts.len()
                );
            }
        }
        if seq_count >= 1000 && bl_core::term::live_progress() {
            eprint!("\r\x1b[2K");
        }
        return Ok(Value::Int(fast_counts.len() as i64));
    }

    // Non-stream: collect sequences first
    let seqs: Vec<String> = match &args[0] {
        Value::DNA(s) | Value::RNA(s) => vec![s.data.clone()],
        Value::Str(s) => vec![s.clone()],
        Value::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                match extract_seq_str(item) {
                    Some(s) => out.push(s),
                    None => {
                        return Err(BioLangError::type_error(
                            format!(
                                "kmer_distinct() list items must be DNA/RNA/Str/Record, got {}",
                                item.type_of()
                            ),
                            None,
                        ))
                    }
                }
            }
            out
        }
        Value::Table(tbl) => {
            let mut out = Vec::new();
            if let Some(col_idx) = tbl.columns.iter().position(|c| c == "seq") {
                for row in tbl.rows.iter() {
                    if col_idx < row.len() {
                        if let Some(s) = extract_seq_str(&row[col_idx]) {
                            out.push(s);
                        }
                    }
                }
            } else {
                return Err(BioLangError::type_error(
                    "kmer_distinct() table must have a 'seq' column",
                    None,
                ));
            }
            out
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "kmer_distinct() requires DNA/RNA/Str/List/Table/Stream, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let total = seqs.len();
    let show_progress = total >= 1000 && bl_core::term::live_progress();
    let mut fast_counts: rustc_hash::FxHashMap<u64, i64> = rustc_hash::FxHashMap::default();
    for (i, seq) in seqs.iter().enumerate() {
        if show_progress && (i % 10000 == 0 || i == total - 1) {
            eprint!(
                "\r\x1b[2Kkmer_distinct: {}/{} sequences ({:.0}%)...",
                i + 1,
                total,
                (i + 1) as f64 / total as f64 * 100.0
            );
        }
        Kmer::count_into(seq, k, &mut fast_counts);
    }
    if show_progress {
        eprint!("\r\x1b[2K");
    }
    Ok(Value::Int(fast_counts.len() as i64))
}

/// Convert u64-keyed kmer counts to Value output.
/// Decodes kmer integers to strings only at the final output stage.
fn fast_counts_to_value<S: std::hash::BuildHasher>(
    counts: std::collections::HashMap<u64, i64, S>,
    k: u8,
    top_n: Option<usize>,
) -> Result<Value> {
    let limit = top_n.unwrap_or(usize::MAX);

    // Streaming mode for large unbounded results — lazy heap-pop iterator
    // Heapify is O(n), then each pop is O(log n). take(20) = O(n + 20 log n) ≈ O(n)
    // vs full sort O(n log n). Massive win when only top-K items consumed.
    const STREAM_THRESHOLD: usize = 50_000;
    if limit >= counts.len() && counts.len() > STREAM_THRESHOLD {
        let n = counts.len();
        eprintln!(
            "{}",
            bl_core::term::err(
                bl_core::term::DIM,
                &format!(
                    "  {} unique k-mers → streaming result (use head(n) or collect to materialize)",
                    n
                )
            )
        );
        let heap: std::collections::BinaryHeap<(i64, std::cmp::Reverse<u64>)> = counts
            .into_iter()
            .map(|(enc, c)| (c, std::cmp::Reverse(enc)))
            .collect();
        // Lazy iterator: pops from max-heap one at a time
        let iter = HeapPopIter { heap }.map(move |(cnt, std::cmp::Reverse(enc))| {
            let kmer_str = (bl_core::bio_core::Kmer { encoded: enc, k }).decode();
            let mut rec = RecordMap::new();
            rec.insert("kmer".to_string(), Value::Str(kmer_str));
            rec.insert("count".to_string(), Value::Int(cnt));
            Value::Record((rec).into())
        });
        return Ok(Value::Stream(bl_core::value::StreamValue::new(
            format!("kmer_count({n})"),
            Box::new(iter),
        )));
    }

    // Table mode with top-N: BinaryHeap partial sort O(n log limit)
    if limit < counts.len() {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let mut heap: BinaryHeap<Reverse<(i64, Reverse<u64>)>> =
            BinaryHeap::with_capacity(limit + 1);
        for (enc, cnt) in &counts {
            heap.push(Reverse((*cnt, Reverse(*enc))));
            if heap.len() > limit {
                heap.pop();
            }
        }
        let mut rows: Vec<Vec<Value>> = heap
            .into_iter()
            .map(|Reverse((cnt, Reverse(enc)))| {
                let kmer_str = (bl_core::bio_core::Kmer { encoded: enc, k }).decode();
                vec![Value::Str(kmer_str), Value::Int(cnt)]
            })
            .collect();
        sort_kmer_rows(&mut rows);
        Ok(Value::Table(Table::new(
            vec!["kmer".into(), "count".into()],
            rows,
        )))
    } else {
        let mut rows: Vec<Vec<Value>> = counts
            .into_iter()
            .map(|(enc, cnt)| {
                let kmer_str = (bl_core::bio_core::Kmer { encoded: enc, k }).decode();
                vec![Value::Str(kmer_str), Value::Int(cnt)]
            })
            .collect();
        sort_kmer_rows(&mut rows);
        Ok(Value::Table(Table::new(
            vec!["kmer".into(), "count".into()],
            rows,
        )))
    }
}

/// Most frequent first; k-mers with the same count in alphabetical order,
/// so the result does not depend on hash-map order. The heaps above keep
/// the same order: among tied counts they drop the alphabetically last.
fn sort_kmer_rows(rows: &mut [Vec<Value>]) {
    rows.sort_by(|a, b| match (&a[0], &a[1], &b[0], &b[1]) {
        (Value::Str(ka), Value::Int(ca), Value::Str(kb), Value::Int(cb)) => {
            cb.cmp(ca).then_with(|| ka.cmp(kb))
        }
        _ => std::cmp::Ordering::Equal,
    });
}

/// Lazy iterator that pops from a BinaryHeap one item at a time (max first).
struct HeapPopIter<T: Ord> {
    heap: std::collections::BinaryHeap<T>,
}

impl<T: Ord> Iterator for HeapPopIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        self.heap.pop()
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.heap.len(), Some(self.heap.len()))
    }
}

fn builtin_kmer_spectrum(args: Vec<Value>) -> Result<Value> {
    let counts_table = match &args[0] {
        Value::Table(t) => t,
        other => {
            return Err(BioLangError::type_error(
                format!("kmer_spectrum() requires Table, got {}", other.type_of()),
                None,
            ))
        }
    };
    // Extract count column (second column)
    let count_idx = if counts_table.columns.len() > 1 { 1 } else { 0 };
    let mut freq_map: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    for row in counts_table.rows.iter() {
        if let Some(cnt) = row.get(count_idx).and_then(Value::as_whole) {
            *freq_map.entry(cnt).or_insert(0) += 1;
        }
    }
    let mut rows: Vec<Vec<Value>> = freq_map
        .into_iter()
        .map(|(freq, cnt)| vec![Value::Int(freq), Value::Int(cnt)])
        .collect();
    rows.sort_by_key(|r| if let Value::Int(f) = &r[0] { *f } else { 0 });
    Ok(Value::Table(Table::new(
        vec!["frequency".into(), "count".into()],
        rows,
    )))
}

fn builtin_minimizers(args: Vec<Value>) -> Result<Value> {
    use bl_core::bio_core::Kmer;
    let seq = match &args[0] {
        Value::DNA(s) | Value::RNA(s) => &s.data,
        Value::Str(s) => s,
        other => {
            return Err(BioLangError::type_error(
                format!("minimizers() requires DNA/RNA/Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let k = packed_kmer_size(&args[1], "minimizers")?;
    let w = match &args[2] {
        Value::Int(n) if *n > 0 => *n as usize,
        Value::Int(n) => {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!("minimizers() w must be at least 1, got {n}"),
                None,
            ))
        }
        other => {
            return Err(BioLangError::type_error(
                format!("minimizers() w must be Int, got {}", other.type_of()),
                None,
            ))
        }
    };

    let mins = Kmer::minimizers(seq, k, w);
    let result: Vec<Value> = mins
        .into_iter()
        .map(|(km, pos)| {
            let mut rec = RecordMap::new();
            rec.insert("kmer".to_string(), Value::Kmer(km));
            rec.insert("pos".to_string(), Value::Int(pos as i64));
            Value::Record((rec).into())
        })
        .collect();
    Ok(Value::List((result).into()))
}

// ── GAP 3: Streaming builtins ───────────────────────────────────

fn builtin_stream_chunks(args: Vec<Value>) -> Result<Value> {
    let stream = match &args[0] {
        Value::Stream(s) => s.clone(),
        Value::List(items) => StreamValue::from_list("list", (items).as_ref().clone()),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "stream_chunks() requires Stream or List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let n = bl_core::bio_rows::whole_number(&args[1], "stream_chunks")?;
    if n == 0 {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "stream_chunks() chunk size must be > 0",
            None,
        ));
    }

    let source = stream.clone();
    let inner = Arc::new(Mutex::new(stream));
    let chunk_iter = std::iter::from_fn(move || {
        let s = inner.lock().unwrap();
        let mut chunk = Vec::new();
        for _ in 0..n {
            match s.next() {
                Some(v) => chunk.push(v),
                None => break,
            }
        }
        if chunk.is_empty() {
            None
        } else {
            Some(Value::List((chunk).into()))
        }
    });

    Ok(Value::Stream(source.derive("chunks", Box::new(chunk_iter))))
}

fn builtin_stream_take(args: Vec<Value>) -> Result<Value> {
    let stream = match &args[0] {
        Value::Stream(s) => s.clone(),
        Value::List(items) => StreamValue::from_list("list", (items).as_ref().clone()),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "stream_take() requires Stream or List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let n = bl_core::bio_rows::whole_number(&args[1], "stream_take")?;
    let mut result = Vec::new();
    for _ in 0..n {
        match stream.next_checked()? {
            Some(v) => {
                bl_core::memory::room(&mut result, "the result")?;
                result.push(v);
            }
            None => break,
        }
    }
    Ok(Value::List((result).into()))
}

fn builtin_stream_skip(args: Vec<Value>) -> Result<Value> {
    let stream = match &args[0] {
        Value::Stream(s) => s.clone(),
        Value::List(items) => StreamValue::from_list("list", (items).as_ref().clone()),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "stream_skip() requires Stream or List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let n = bl_core::bio_rows::whole_number(&args[1], "stream_skip")?;
    // Skip n items
    for _ in 0..n {
        if stream.next_checked()?.is_none() {
            break;
        }
    }
    // Return remaining as stream
    let source = stream.clone();
    let inner = Arc::new(Mutex::new(stream));
    let rest_iter = std::iter::from_fn(move || inner.lock().unwrap().next());
    Ok(Value::Stream(source.derive("skip", Box::new(rest_iter))))
}

fn builtin_memory_usage() -> Result<Value> {
    // The process's resident memory now and at its peak, as the operating
    // system counts it (the working set on Windows). The old record had a
    // `heap_bytes` that was always 0. Nil where there is no process to ask,
    // as in the browser.
    let (rss, peak) = process_memory();
    let mut rec = RecordMap::new();
    let as_value = |bytes: Option<u64>| bytes.map_or(Value::Nil, |b| Value::Int(b as i64));
    rec.insert("rss_bytes".to_string(), as_value(rss));
    rec.insert("peak_rss_bytes".to_string(), as_value(peak));
    Ok(Value::Record((rec).into()))
}

/// Resident set size and its peak, in bytes, from the operating system.
#[cfg(target_os = "linux")]
fn process_memory() -> (Option<u64>, Option<u64>) {
    // /proc/self/status gives both in kB: VmRSS now, VmHWM the high-water mark.
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return (None, None);
    };
    let field = |key: &str| {
        status.lines().find_map(|line| {
            let rest = line.strip_prefix(key)?.trim().strip_suffix("kB")?;
            rest.trim().parse::<u64>().ok().map(|kb| kb * 1024)
        })
    };
    (field("VmRSS:"), field("VmHWM:"))
}

#[cfg(windows)]
fn process_memory() -> (Option<u64>, Option<u64>) {
    #[repr(C)]
    #[allow(non_snake_case)]
    struct ProcessMemoryCounters {
        cb: u32,
        PageFaultCount: u32,
        PeakWorkingSetSize: usize,
        WorkingSetSize: usize,
        QuotaPeakPagedPoolUsage: usize,
        QuotaPagedPoolUsage: usize,
        QuotaPeakNonPagedPoolUsage: usize,
        QuotaNonPagedPoolUsage: usize,
        PagefileUsage: usize,
        PeakPagefileUsage: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            counters: *mut ProcessMemoryCounters,
            size: u32,
        ) -> i32;
    }
    let size = std::mem::size_of::<ProcessMemoryCounters>() as u32;
    // SAFETY: the counters are a plain C struct of the size passed, and the
    // pseudo-handle from GetCurrentProcess needs no closing.
    unsafe {
        let mut counters: ProcessMemoryCounters = std::mem::zeroed();
        counters.cb = size;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) == 0 {
            return (None, None);
        }
        (
            Some(counters.WorkingSetSize as u64),
            Some(counters.PeakWorkingSetSize as u64),
        )
    }
}

#[cfg(target_os = "macos")]
fn process_memory() -> (Option<u64>, Option<u64>) {
    // mach_task_basic_info (MACH_TASK_BASIC_INFO = 20), packed to 4 bytes.
    #[repr(C, packed(4))]
    struct MachTaskBasicInfo {
        virtual_size: u64,
        resident_size: u64,
        resident_size_max: u64,
        user_time: [i32; 2],
        system_time: [i32; 2],
        policy: i32,
        suspend_count: i32,
    }
    extern "C" {
        static mach_task_self_: u32;
        fn task_info(task: u32, flavor: i32, info: *mut MachTaskBasicInfo, count: *mut u32) -> i32;
    }
    let mut count = (std::mem::size_of::<MachTaskBasicInfo>() / 4) as u32;
    // SAFETY: task_info writes at most `count` 32-bit words into the struct.
    unsafe {
        let mut info: MachTaskBasicInfo = std::mem::zeroed();
        if task_info(mach_task_self_, 20, &mut info, &mut count) != 0 {
            return (None, None);
        }
        let (now, peak) = (info.resident_size, info.resident_size_max);
        (Some(now), Some(peak))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn process_memory() -> (Option<u64>, Option<u64>) {
    (None, None)
}

// ── GAP 6: Typed table columns ──────────────────────────────────

fn builtin_table_col_types(args: Vec<Value>) -> Result<Value> {
    let t = match &args[0] {
        Value::Table(t) => t,
        other => {
            return Err(BioLangError::type_error(
                format!("table_col_types() requires Table, got {}", other.type_of()),
                None,
            ))
        }
    };
    let mut types = RecordMap::new();
    for (ci, col) in t.columns.iter().enumerate() {
        let mut type_name = "Nil";
        for row in t.rows.iter() {
            if let Some(val) = row.get(ci) {
                match val {
                    Value::Nil => {}
                    _ => {
                        type_name = match val {
                            Value::Int(_) => "Int",
                            Value::Float(_) => "Float",
                            Value::Str(_) => "Str",
                            Value::Bool(_) => "Bool",
                            _ => "Mixed",
                        };
                        break;
                    }
                }
            }
        }
        types.insert(col.clone(), Value::Str(type_name.to_string()));
    }
    Ok(Value::Record((types).into()))
}

fn builtin_table_set_col_type(args: Vec<Value>) -> Result<Value> {
    let t = match &args[0] {
        Value::Table(t) => t.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "table_set_col_type() requires Table, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let col = match &args[1] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "table_set_col_type() col must be Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let type_str = match &args[2] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "table_set_col_type() type must be Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let mut schema = RecordMap::new();
    for c in &t.columns {
        schema.insert(c.clone(), Value::Str("Any".to_string()));
    }
    schema.insert(col, Value::Str(type_str));

    let mut result = RecordMap::new();
    result.insert("table".to_string(), Value::Table(t));
    result.insert("schema".to_string(), Value::Record((schema).into()));
    Ok(Value::Record((result).into()))
}

fn builtin_table_validate(args: Vec<Value>) -> Result<Value> {
    let rec = match &args[0] {
        Value::Record(r) => r,
        other => {
            return Err(BioLangError::type_error(
                format!("table_validate() requires Record, got {}", other.type_of()),
                None,
            ))
        }
    };

    let table = match rec.get("table") {
        Some(Value::Table(t)) => t,
        _ => {
            let mut result = RecordMap::new();
            result.insert("valid".to_string(), Value::Bool(false));
            result.insert(
                "errors".to_string(),
                Value::List((vec![Value::Str("missing 'table' field".into())]).into()),
            );
            return Ok(Value::Record((result).into()));
        }
    };
    let schema = match rec.get("schema") {
        Some(Value::Record(s)) => s,
        _ => {
            let mut result = RecordMap::new();
            result.insert("valid".to_string(), Value::Bool(true));
            result.insert("errors".to_string(), Value::List((vec![]).into()));
            return Ok(Value::Record((result).into()));
        }
    };

    let mut errors = Vec::new();
    for (col, type_val) in schema.iter() {
        let type_str = match type_val {
            Value::Str(s) => s.as_str(),
            _ => continue,
        };
        if type_str == "Any" {
            continue;
        }
        if let Some(ci) = table.col_index(col) {
            for (ri, row) in table.rows.iter().enumerate() {
                if let Some(val) = row.get(ci) {
                    let actual = format!("{}", val.type_of());
                    if actual != type_str && !matches!(val, Value::Nil) {
                        errors.push(Value::Str(format!(
                            "row {ri}, col '{col}': expected {type_str}, got {actual}"
                        )));
                    }
                }
            }
        }
    }

    let mut result = RecordMap::new();
    result.insert("valid".to_string(), Value::Bool(errors.is_empty()));
    result.insert("errors".to_string(), Value::List((errors).into()));
    Ok(Value::Record((result).into()))
}

fn builtin_table_schema(args: Vec<Value>) -> Result<Value> {
    let t = match &args[0] {
        Value::Table(t) => t,
        other => {
            return Err(BioLangError::type_error(
                format!("table_schema() requires Table, got {}", other.type_of()),
                None,
            ))
        }
    };
    let mut result = RecordMap::new();
    result.insert(
        "columns".to_string(),
        Value::List(
            t.columns
                .iter()
                .map(|c| Value::Str(c.clone()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    // Infer types
    let mut types = Vec::new();
    for ci in 0..t.columns.len() {
        let mut type_name = "Nil".to_string();
        for row in t.rows.iter() {
            if let Some(val) = row.get(ci) {
                if !matches!(val, Value::Nil) {
                    type_name = format!("{}", val.type_of());
                    break;
                }
            }
        }
        types.push(Value::Str(type_name));
    }
    result.insert("types".to_string(), Value::List((types).into()));
    result.insert("nrow".to_string(), Value::Int(t.num_rows() as i64));
    result.insert("ncol".to_string(), Value::Int(t.num_cols() as i64));
    Ok(Value::Record((result).into()))
}

fn builtin_table_cast(args: Vec<Value>) -> Result<Value> {
    let t = match &args[0] {
        Value::Table(t) => t.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("table_cast() requires Table, got {}", other.type_of()),
                None,
            ))
        }
    };
    let col = match &args[1] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("table_cast() col must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let target_type = match &args[2] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("table_cast() type must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };

    let ci = t.col_index(&col).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("column '{col}' not found"),
            None,
        )
    })?;

    let mut new_rows = t.rows.to_vec();
    for row in &mut new_rows {
        if let Some(val) = row.get(ci).cloned() {
            row[ci] = match target_type.as_str() {
                "Int" => match &val {
                    Value::Int(_) => val,
                    Value::Float(f) => Value::Int(*f as i64),
                    Value::Str(s) => s.parse::<i64>().map(Value::Int).unwrap_or(Value::Nil),
                    _ => Value::Nil,
                },
                "Float" => match &val {
                    Value::Float(_) => val,
                    Value::Int(n) => Value::Float(*n as f64),
                    Value::Str(s) => s.parse::<f64>().map(Value::Float).unwrap_or(Value::Nil),
                    _ => Value::Nil,
                },
                "Str" => Value::Str(format!("{val}")),
                _ => val,
            };
        }
    }
    Ok(Value::Table(Table::new(t.columns.clone(), new_rows)))
}

// ── GAP 7: Pipe fusion (explicit builtin) ───────────────────────

/// `concat` of two values of the same kind.
fn concat_two(left: Value, right: Value) -> Result<Value> {
    match (&left, &right) {
        (Value::List(a), Value::List(b)) => {
            let mut result: Vec<Value> = a.as_ref().clone();
            result.extend(b.iter().cloned());
            Ok(Value::List(result.into()))
        }
        (Value::Str(a), Value::Str(b)) => Ok(Value::Str(format!("{a}{b}"))),
        // Building a longer sequence from parts is the obvious reading of
        // concat() on two sequences, and what the tutorials assume. Joining
        // different alphabets is a mistake rather than a coercion, so the
        // mixed cases fall through to the error below.
        (Value::DNA(a), Value::DNA(b)) => Ok(Value::DNA(bl_core::value::BioSequence {
            data: format!("{}{}", a.data, b.data),
        })),
        (Value::RNA(a), Value::RNA(b)) => Ok(Value::RNA(bl_core::value::BioSequence {
            data: format!("{}{}", a.data, b.data),
        })),
        (Value::Protein(a), Value::Protein(b)) => Ok(Value::Protein(bl_core::value::BioSequence {
            data: format!("{}{}", a.data, b.data),
        })),
        _ => Err(BioLangError::type_error(
            format!(
                "concat() joins Lists, Strs, Tables, or sequences of one kind, got {} and {}",
                left.type_of(),
                right.type_of()
            ),
            None,
        )),
    }
}

fn builtin_pipe_fuse(_args: Vec<Value>) -> Result<Value> {
    // The interpreter runs the steps (see `call_hof_with_values`); this is
    // reached only without one.
    Err(BioLangError::type_error(
        "pipe_fuse() calls functions and needs the interpreter; use it outside @compile functions",
        None,
    ))
}

// ── GAP 8: Data provenance builtins ─────────────────────────────

fn builtin_with_provenance(args: Vec<Value>) -> Result<Value> {
    let value = args[0].clone();
    let meta = match &args[1] {
        Value::Record(m) => m.clone(),
        Value::Str(s) => {
            let mut m = RecordMap::new();
            m.insert("operation".to_string(), Value::Str(s.clone()));
            (m).into()
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "with_provenance() meta must be Record or Str, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let mut prov = RecordMap::new();
    prov.insert(
        "timestamp".to_string(),
        Value::Str(chrono::Utc::now().to_rfc3339()),
    );
    for (k, v) in meta.iter() {
        prov.insert(k.clone(), v.clone());
    }

    let mut result = RecordMap::new();
    result.insert("__value".to_string(), value);
    result.insert("__provenance".to_string(), Value::Record((prov).into()));
    Ok(Value::Record((result).into()))
}

fn builtin_provenance(args: Vec<Value>) -> Result<Value> {
    match &args[0] {
        Value::Record(map) => match map.get("__provenance") {
            Some(prov) => Ok(prov.clone()),
            None => Ok(Value::Nil),
        },
        _ => Ok(Value::Nil),
    }
}

fn builtin_provenance_chain(args: Vec<Value>) -> Result<Value> {
    let mut chain = Vec::new();
    let mut current = args[0].clone();
    for _ in 0..100 {
        // Safety limit
        match &current {
            Value::Record(map) => {
                if let Some(prov) = map.get("__provenance") {
                    chain.push(prov.clone());
                    if let Value::Record(p) = prov {
                        if let Some(parent) = p.get("parent") {
                            current = parent.clone();
                            continue;
                        }
                    }
                }
                break;
            }
            _ => break,
        }
    }
    Ok(Value::List((chain).into()))
}

/// A checkpoint name as a file name: letters, digits, `-`, `_` and `.`, not
/// starting with `.`. Anything else (a path separator, `..`, a drive letter)
/// could write outside the checkpoint folder, so it is refused.
fn checkpoint_name(value: &Value, func: &str) -> Result<String> {
    let name = match value {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("{func}() name must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    if name.is_empty() || name.starts_with('.') || !name.chars().all(allowed) {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "{func}(): checkpoint name {name:?} must be letters, digits, '-', '_' or '.', and not start with '.'"
            ),
            None,
        ));
    }
    Ok(name)
}

/// Where a checkpoint lives: `~/.biolang/checkpoints/<name>.json`. The program
/// around a build without a file system knows what `~` is (npm/index.js).
#[cfg(not(feature = "native"))]
fn checkpoint_path(name: &str, _func: &str) -> Result<std::path::PathBuf> {
    Ok(format!("~/.biolang/checkpoints/{name}.json").into())
}

#[cfg(feature = "native")]
fn checkpoint_path(name: &str, func: &str) -> Result<std::path::PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("{func}(): no home folder to keep checkpoints in"),
            None,
        )
    })?;
    Ok(home
        .join(".biolang")
        .join("checkpoints")
        .join(format!("{name}.json")))
}

/// `checkpoint(name, value)` saves `value` as JSON and returns it.
/// `resume_checkpoint(name)` reads it back as a value (nil when there is
/// none). JSON keeps records, lists, strings, numbers, booleans and nil; a
/// sequence is kept as its letters and a table as a list of records.
fn builtin_checkpoint(args: Vec<Value>) -> Result<Value> {
    let name = checkpoint_name(&args[0], "checkpoint")?;
    let path = checkpoint_path(&name, "checkpoint")?;
    let io_error = |e: std::io::Error| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("checkpoint(): cannot write '{}': {e}", path.display()),
            None,
        )
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io_error)?;
    }
    let json = serde_json::to_string(&crate::json::value_to_json(&args[1])).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("checkpoint(): cannot save the value as JSON: {e}"),
            None,
        )
    })?;
    bl_core::disk::write(&path, json).map_err(io_error)?;
    Ok(args[1].clone())
}

fn builtin_resume_checkpoint(args: Vec<Value>) -> Result<Value> {
    let name = checkpoint_name(&args[0], "resume_checkpoint")?;
    let path = checkpoint_path(&name, "resume_checkpoint")?;
    if !bl_core::disk::exists(&path) {
        return Ok(Value::Nil);
    }
    let contents = bl_core::disk::read_to_string(&path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("resume_checkpoint(): cannot read '{}': {e}", path.display()),
            None,
        )
    })?;
    let json: serde_json::Value = serde_json::from_str(&contents).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!(
                "resume_checkpoint(): '{}' is not a saved checkpoint: {e}",
                path.display()
            ),
            None,
        )
    })?;
    Ok(crate::json::json_to_value(json))
}

// ── Builtin modules ─────────────────────────────────────────────────────

/// One module of builtins: the names it registers, the names it answers
/// for, and how it runs them.
pub(crate) struct Module {
    // Read by nothing at run time: it labels each entry of the table below
    // and shows in a debugger, which is all it is for.
    #[allow(dead_code)]
    pub(crate) name: &'static str,
    pub(crate) list: fn() -> Vec<(&'static str, Arity)>,
    pub(crate) claims: fn(&str) -> bool,
    pub(crate) call: fn(&str, Vec<Value>) -> Result<Value>,
}

struct ModuleTable {
    modules: Vec<Module>,
    /// Registered name -> index of the module that runs it.
    owner: std::collections::HashMap<&'static str, usize>,
}

fn module_table() -> &'static ModuleTable {
    static TABLE: std::sync::OnceLock<ModuleTable> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let modules = modules();
        let mut owner = std::collections::HashMap::new();
        for (index, module) in modules.iter().enumerate() {
            for (name, _) in (module.list)() {
                owner.entry(name).or_insert(index);
            }
        }
        ModuleTable { modules, owner }
    })
}

/// The module that runs `name`, if any does. A registered name is found by
/// one lookup; a name a module answers for without registering (an alias)
/// falls back to asking each module in order.
pub(crate) fn module_for(name: &str) -> Option<&'static Module> {
    let table = module_table();
    match table.owner.get(name) {
        Some(index) => table.modules.get(*index),
        None => table.modules.iter().find(|module| (module.claims)(name)),
    }
}

/// The builtin groups compiled into this build (the builtins-* features). A
/// slim WASM build reports what it can run through this.
pub fn enabled_builtin_groups() -> Vec<&'static str> {
    let mut groups = Vec::new();
    if cfg!(feature = "builtins-omics") {
        groups.push("omics");
    }
    if cfg!(feature = "builtins-genetics") {
        groups.push("genetics");
    }
    if cfg!(feature = "builtins-clinical") {
        groups.push("clinical");
    }
    if cfg!(feature = "builtins-plots") {
        groups.push("plots");
    }
    if cfg!(feature = "builtins-excel") {
        groups.push("excel");
    }
    if cfg!(feature = "builtins-docs") {
        groups.push("docs");
    }
    groups
}

/// Every builtin module, in the order a call is offered to them. The first
/// module that claims a name runs it.
pub(crate) fn modules() -> Vec<Module> {
    vec![
        Module {
            name: "text_ops",
            list: crate::text_ops::text_builtin_list,
            claims: crate::text_ops::is_text_builtin,
            call: crate::text_ops::call_text_builtin,
        },
        Module {
            name: "hash",
            list: crate::hash::hash_builtin_list,
            claims: crate::hash::is_hash_builtin,
            call: crate::hash::call_hash_builtin,
        },
        Module {
            name: "datetime",
            list: crate::datetime::datetime_builtin_list,
            claims: crate::datetime::is_datetime_builtin,
            call: crate::datetime::call_datetime_builtin,
        },
        Module {
            name: "json",
            list: crate::json::json_builtin_list,
            claims: crate::json::is_json_builtin,
            call: crate::json::call_json_builtin,
        },
        #[cfg(feature = "files")]
        Module {
            name: "fs",
            list: crate::fs::fs_builtin_list,
            claims: crate::fs::is_fs_builtin,
            call: crate::fs::call_fs_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "references",
            list: crate::references::reference_builtin_list,
            claims: crate::references::is_reference_builtin,
            call: crate::references::call_reference_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "interop",
            list: crate::interop::interop_builtin_list,
            claims: crate::interop::is_interop_builtin,
            call: crate::interop::call_interop_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "http",
            list: crate::http::http_builtin_list,
            claims: crate::http::is_http_builtin,
            call: crate::http::call_http_builtin,
        },
        Module {
            name: "regex_ops",
            list: crate::regex_ops::regex_builtin_list,
            claims: crate::regex_ops::is_regex_builtin,
            call: crate::regex_ops::call_regex_builtin,
        },
        Module {
            name: "table_meta",
            list: crate::table_meta::table_meta_builtin_list,
            claims: crate::table_meta::is_table_meta_builtin,
            call: crate::table_meta::call_table_meta_builtin,
        },
        #[cfg(feature = "builtins-excel")]
        Module {
            name: "excel",
            list: crate::excel::excel_builtin_list,
            claims: crate::excel::is_excel_builtin,
            call: crate::excel::call_excel_builtin,
        },
        Module {
            name: "stat_formats",
            list: crate::stat_formats::stat_formats_builtin_list,
            claims: crate::stat_formats::is_stat_formats_builtin,
            call: crate::stat_formats::call_stat_formats_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "h5ad",
            list: crate::h5ad::h5ad_builtin_list,
            claims: crate::h5ad::is_h5ad_builtin,
            call: crate::h5ad::call_h5ad_builtin,
        },
        Module {
            name: "mixed",
            list: crate::mixed::mixed_builtin_list,
            claims: crate::mixed::is_mixed_builtin,
            call: crate::mixed::call_mixed_builtin,
        },
        Module {
            name: "expression_models",
            list: crate::expression_models::expression_builtin_list,
            claims: crate::expression_models::is_expression_builtin,
            call: crate::expression_models::call_expression_builtin,
        },
        Module {
            name: "design",
            list: crate::design::design_builtin_list,
            claims: crate::design::is_design_builtin,
            call: crate::design::call_design_builtin,
        },
        Module {
            name: "csv",
            list: crate::csv::csv_builtin_list,
            claims: crate::csv::is_csv_builtin,
            call: crate::csv::call_csv_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "parquet",
            list: crate::parquet::parquet_builtin_list,
            claims: crate::parquet::is_parquet_builtin,
            call: crate::parquet::call_parquet_builtin,
        },
        Module {
            name: "table_ops",
            list: crate::table_ops::table_builtin_list,
            claims: crate::table_ops::is_table_builtin,
            call: crate::table_ops::call_table_builtin,
        },
        #[cfg(feature = "builtins-genetics")]
        Module {
            name: "hmm",
            list: crate::hmm::hmm_builtin_list,
            claims: crate::hmm::is_hmm_builtin,
            call: crate::hmm::call_hmm_builtin,
        },
        Module {
            name: "stats",
            list: crate::stats::stats_builtin_list,
            claims: crate::stats::is_stats_builtin,
            call: crate::stats::call_stats_builtin,
        },
        #[cfg(feature = "builtins-plots")]
        Module {
            name: "plot",
            list: crate::plot::plot_builtin_list,
            claims: crate::plot::is_plot_builtin,
            call: crate::plot::call_plot_builtin,
        },
        Module {
            name: "matrix",
            list: crate::matrix::matrix_builtin_list,
            claims: crate::matrix::is_matrix_builtin,
            call: crate::matrix::call_matrix_builtin,
        },
        #[cfg(feature = "builtins-plots")]
        Module {
            name: "bio_plots",
            list: crate::bio_plots::bio_plots_builtin_list,
            claims: crate::bio_plots::is_bio_plots_builtin,
            call: crate::bio_plots::call_bio_plots_builtin,
        },
        Module {
            name: "viz",
            list: crate::viz::viz_builtin_list,
            claims: crate::viz::is_viz_builtin,
            call: crate::viz::call_viz_builtin,
        },
        Module {
            name: "sparse",
            list: crate::sparse::sparse_builtin_list,
            claims: crate::sparse::is_sparse_builtin,
            call: crate::sparse::call_sparse_builtin,
        },
        Module {
            name: "bio_ops",
            list: crate::bio_ops::bio_ops_builtin_list,
            claims: crate::bio_ops::is_bio_ops_builtin,
            call: crate::bio_ops::call_bio_ops_builtin,
        },
        #[cfg(feature = "files")]
        Module {
            name: "enrich",
            list: crate::enrich::enrich_builtin_list,
            claims: crate::enrich::is_enrich_builtin,
            call: crate::enrich::call_enrich_builtin,
        },
        #[cfg(feature = "apis")]
        Module {
            name: "apis",
            list: crate::apis::apis_builtin_list,
            claims: crate::apis::is_apis_builtin,
            call: crate::apis::call_apis_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "container",
            list: crate::container::container_builtin_list,
            claims: crate::container::is_container_builtin,
            call: crate::container::call_container_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "provenance",
            list: crate::provenance::provenance_builtin_list,
            claims: crate::provenance::is_provenance_builtin,
            call: crate::provenance::call_provenance_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "anndata_zarr",
            list: crate::anndata_zarr::anndata_builtin_list,
            claims: crate::anndata_zarr::is_anndata_builtin,
            call: crate::anndata_zarr::call_anndata_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "llm",
            list: crate::llm::llm_builtin_list,
            claims: crate::llm::is_llm_builtin,
            call: crate::llm::call_llm_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "transfer",
            list: crate::transfer::transfer_builtin_list,
            claims: crate::transfer::is_transfer_builtin,
            call: crate::transfer::call_transfer_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "nf_parse",
            list: crate::nf_parse::nf_parse_builtin_list,
            claims: crate::nf_parse::is_nf_parse_builtin,
            call: crate::nf_parse::call_nf_parse_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "notify",
            list: crate::notify::notify_builtin_list,
            claims: crate::notify::is_notify_builtin,
            call: crate::notify::call_notify_builtin,
        },
        #[cfg(feature = "native")]
        Module {
            name: "sqlite",
            list: crate::sqlite::sqlite_builtin_list,
            claims: crate::sqlite::is_sqlite_builtin,
            call: crate::sqlite::call_sqlite_builtin,
        },
        #[cfg(feature = "builtins-docs")]
        Module {
            name: "markdown",
            list: crate::markdown::markdown_builtin_list,
            claims: crate::markdown::is_markdown_builtin,
            call: crate::markdown::call_markdown_builtin,
        },
        #[cfg(feature = "builtins-docs")]
        Module {
            name: "graph",
            list: crate::graph::graph_builtin_list,
            claims: crate::graph::is_graph_builtin,
            call: crate::graph::call_graph_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "singlecell",
            list: crate::singlecell::singlecell_builtin_list,
            claims: crate::singlecell::is_singlecell_builtin,
            call: crate::singlecell::call_singlecell_builtin,
        },
        Module {
            name: "variants",
            list: crate::variants::variants_builtin_list,
            claims: crate::variants::is_variants_builtin,
            call: crate::variants::call_variants_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "rnaseq",
            list: crate::rnaseq::rnaseq_builtin_list,
            claims: crate::rnaseq::is_rnaseq_builtin,
            call: crate::rnaseq::call_rnaseq_builtin,
        },
        #[cfg(feature = "builtins-genetics")]
        Module {
            name: "phylo",
            list: crate::phylo::phylo_builtin_list,
            claims: crate::phylo::is_phylo_builtin,
            call: crate::phylo::call_phylo_builtin,
        },
        #[cfg(feature = "builtins-genetics")]
        Module {
            name: "tree_ops",
            list: crate::tree_ops::tree_ops_builtin_list,
            claims: crate::tree_ops::is_tree_ops_builtin,
            call: crate::tree_ops::call_tree_ops_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "chipseq",
            list: crate::chipseq::chipseq_builtin_list,
            claims: crate::chipseq::is_chipseq_builtin,
            call: crate::chipseq::call_chipseq_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "microbiome",
            list: crate::microbiome::microbiome_builtin_list,
            claims: crate::microbiome::is_microbiome_builtin,
            call: crate::microbiome::call_microbiome_builtin,
        },
        Module {
            name: "stats_extra",
            list: crate::stats_extra::stats_extra_builtin_list,
            claims: crate::stats_extra::is_stats_extra_builtin,
            call: crate::stats_extra::call_stats_extra_builtin,
        },
        #[cfg(feature = "builtins-clinical")]
        Module {
            name: "biostat",
            list: crate::biostat::biostat_builtin_list,
            claims: crate::biostat::is_biostat_builtin,
            call: crate::biostat::call_biostat_builtin,
        },
        #[cfg(feature = "builtins-clinical")]
        Module {
            name: "outbreak",
            list: crate::outbreak::outbreak_builtin_list,
            claims: crate::outbreak::is_outbreak_builtin,
            call: crate::outbreak::call_outbreak_builtin,
        },
        #[cfg(feature = "builtins-clinical")]
        Module {
            name: "epi",
            list: crate::epi::epi_builtin_list,
            claims: crate::epi::is_epi_builtin,
            call: crate::epi::call_epi_builtin,
        },
        #[cfg(feature = "builtins-clinical")]
        Module {
            name: "medcode",
            list: crate::medcode::medcode_builtin_list,
            claims: crate::medcode::is_medcode_builtin,
            call: crate::medcode::call_medcode_builtin,
        },
        #[cfg(feature = "builtins-clinical")]
        Module {
            name: "dose_response",
            list: crate::dose_response::dose_response_builtin_list,
            claims: crate::dose_response::is_dose_response_builtin,
            call: crate::dose_response::call_dose_response_builtin,
        },
        Module {
            name: "statistics",
            list: crate::statistics::statistics_builtin_list,
            claims: crate::statistics::is_statistics_builtin,
            call: crate::statistics::call_statistics_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "qpcr",
            list: crate::qpcr::qpcr_builtin_list,
            claims: crate::qpcr::is_qpcr_builtin,
            call: crate::qpcr::call_qpcr_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "proteomics",
            list: crate::proteomics::proteomics_builtin_list,
            claims: crate::proteomics::is_proteomics_builtin,
            call: crate::proteomics::call_proteomics_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "methylation",
            list: crate::methylation::methylation_builtin_list,
            claims: crate::methylation::is_methylation_builtin,
            call: crate::methylation::call_methylation_builtin,
        },
        #[cfg(feature = "builtins-genetics")]
        Module {
            name: "structure",
            list: crate::structure::structure_builtin_list,
            claims: crate::structure::is_structure_builtin,
            call: crate::structure::call_structure_builtin,
        },
        #[cfg(feature = "builtins-genetics")]
        Module {
            name: "structure_ops",
            list: crate::structure_ops::structure_ops_builtin_list,
            claims: crate::structure_ops::is_structure_ops_builtin,
            call: crate::structure_ops::call_structure_ops_builtin,
        },
        #[cfg(feature = "builtins-genetics")]
        Module {
            name: "network",
            list: crate::network::network_builtin_list,
            claims: crate::network::is_network_builtin,
            call: crate::network::call_network_builtin,
        },
        #[cfg(feature = "builtins-genetics")]
        Module {
            name: "popgen",
            list: crate::popgen::popgen_builtin_list,
            claims: crate::popgen::is_popgen_builtin,
            call: crate::popgen::call_popgen_builtin,
        },
        #[cfg(feature = "files")]
        Module {
            name: "tumor",
            list: crate::tumor::tumor_builtin_list,
            claims: crate::tumor::is_tumor_builtin,
            call: crate::tumor::call_tumor_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "crispr",
            list: crate::crispr::crispr_builtin_list,
            claims: crate::crispr::is_crispr_builtin,
            call: crate::crispr::call_crispr_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "immune",
            list: crate::immune::immune_builtin_list,
            claims: crate::immune::is_immune_builtin,
            call: crate::immune::call_immune_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "deconvolution",
            list: crate::deconvolution::deconvolution_builtin_list,
            claims: crate::deconvolution::is_deconvolution_builtin,
            call: crate::deconvolution::call_deconvolution_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "metabolomics",
            list: crate::metabolomics::metabolomics_builtin_list,
            claims: crate::metabolomics::is_metabolomics_builtin,
            call: crate::metabolomics::call_metabolomics_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "longread",
            list: crate::longread::longread_builtin_list,
            claims: crate::longread::is_longread_builtin,
            call: crate::longread::call_longread_builtin,
        },
        Module {
            name: "motif",
            list: crate::motif::motif_builtin_list,
            claims: crate::motif::is_motif_builtin,
            call: crate::motif::call_motif_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "cnv",
            list: crate::cnv::cnv_builtin_list,
            claims: crate::cnv::is_cnv_builtin,
            call: crate::cnv::call_cnv_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "hic",
            list: crate::hic::hic_builtin_list,
            claims: crate::hic::is_hic_builtin,
            call: crate::hic::call_hic_builtin,
        },
        #[cfg(feature = "builtins-omics")]
        Module {
            name: "atac",
            list: crate::atac::atac_builtin_list,
            claims: crate::atac::is_atac_builtin,
            call: crate::atac::call_atac_builtin,
        },
        #[cfg(feature = "builtins-clinical")]
        Module {
            name: "drug",
            list: crate::drug::drug_builtin_list,
            claims: crate::drug::is_drug_builtin,
            call: crate::drug::call_drug_builtin,
        },
        #[cfg(feature = "builtins-genetics")]
        Module {
            name: "gwas",
            list: crate::gwas::gwas_builtin_list,
            claims: crate::gwas::is_gwas_builtin,
            call: crate::gwas::call_gwas_builtin,
        },
        Module {
            name: "annotation",
            list: crate::annotation::annotation_builtin_list,
            claims: crate::annotation::is_annotation_builtin,
            call: crate::annotation::call_annotation_builtin,
        },
        Module {
            name: "seq",
            list: crate::seq::seq_builtin_list,
            claims: crate::seq::is_seq_builtin,
            call: crate::seq::call_seq_builtin,
        },
        Module {
            name: "genbank",
            list: crate::genbank::genbank_builtin_list,
            claims: crate::genbank::is_genbank_builtin,
            call: crate::genbank::call_genbank_builtin,
        },
        Module {
            name: "search_results",
            list: crate::search_results::search_results_builtin_list,
            claims: crate::search_results::is_search_results_builtin,
            call: crate::search_results::call_search_results_builtin,
        },
        Module {
            name: "alignment_files",
            list: crate::alignment_files::alignment_files_builtin_list,
            claims: crate::alignment_files::is_alignment_files_builtin,
            call: crate::alignment_files::call_alignment_files_builtin,
        },
        Module {
            name: "seq_properties",
            list: crate::seq_properties::seq_properties_builtin_list,
            claims: crate::seq_properties::is_seq_properties_builtin,
            call: crate::seq_properties::call_seq_properties_builtin,
        },
        #[cfg(not(feature = "native"))]
        Module {
            name: "bio_wasm",
            list: crate::bio_wasm::bio_wasm_builtin_list,
            claims: crate::bio_wasm::is_bio_wasm_builtin,
            call: crate::bio_wasm::call_bio_wasm_builtin,
        },
    ]
}

#[cfg(test)]
mod module_table_tests {
    use super::modules;

    /// A module must answer for every name it registers, and for no name
    /// another module registers; otherwise a call lands somewhere other than
    /// where its arity came from.
    #[test]
    fn each_module_answers_for_exactly_the_names_it_registers() {
        let table = modules();
        let mut wrong = Vec::new();
        for (index, module) in table.iter().enumerate() {
            for (name, _) in (module.list)() {
                if !(module.claims)(name) {
                    wrong.push(format!(
                        "{}: registers {name} but does not answer for it",
                        module.name
                    ));
                }
                if let Some(earlier) = table[..index].iter().find(|m| (m.claims)(name)) {
                    wrong.push(format!(
                        "{}: registers {name}, but {} answers first",
                        module.name, earlier.name
                    ));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "{} problems:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }
}

/// One step of a `get` path: a key of a record or map, or a position in a
/// list.
enum PathStep {
    Key(String),
    Position(usize),
}

/// The steps of a `get`/`pluck` path: `"a.b.0"` (a step that is a whole
/// number also reads a list), or a list of keys and positions for keys that
/// contain a dot.
fn path_steps(path: &Value, func: &str) -> Result<Vec<PathStep>> {
    match path {
        Value::Str(text) => Ok(text
            .split('.')
            .map(|part| match part.parse::<usize>() {
                Ok(n) => PathStep::Position(n),
                Err(_) => PathStep::Key(part.to_string()),
            })
            .collect()),
        Value::List(parts) => parts
            .iter()
            .map(|part| match part {
                Value::Str(key) => Ok(PathStep::Key(key.clone())),
                // A whole Float counts too: R and JavaScript pass 0 as 0.0.
                other if other.as_whole().is_some_and(|n| n >= 0) => Ok(PathStep::Position(
                    other.as_whole().expect("just checked") as usize,
                )),
                other => Err(BioLangError::type_error(
                    format!(
                        "{func}(): a path is keys (Str) and positions (whole numbers from 0), got {}",
                        other.type_of()
                    ),
                    None,
                )),
            })
            .collect(),
        other => Err(BioLangError::type_error(
                format!(
                    "{func}() takes the path as \"a.b.0\" or a list such as [\"a\", \"b\", 0], got {}",
                    other.type_of()
                ),
                None,
            )),
    }
}

/// The value at `path` inside `value`, or None when a step is missing, lands
/// on a value of another kind, or the value found is nil. A position step
/// also finds a key written as that number (`"0"`), since JSON objects may
/// use such keys.
fn follow_path<'a>(value: &'a Value, path: &[PathStep]) -> Option<&'a Value> {
    let mut here = value;
    for step in path {
        here = match (here, step) {
            (Value::Record(fields) | Value::Map(fields), PathStep::Key(key)) => fields.get(key)?,
            (Value::Record(fields) | Value::Map(fields), PathStep::Position(n)) => {
                fields.get(&n.to_string())?
            }
            (Value::List(items), PathStep::Position(n)) => items.get(*n)?,
            _ => return None,
        };
    }
    match here {
        Value::Nil => None,
        found => Some(found),
    }
}

#[cfg(test)]
mod get_and_pluck_tests {
    use super::*;

    fn record(pairs: &[(&str, Value)]) -> Value {
        let mut fields = RecordMap::default();
        for (key, value) in pairs {
            fields.insert(key.to_string(), value.clone());
        }
        Value::Record(fields.into())
    }

    #[test]
    fn get_follows_keys_and_positions_and_never_fails_on_the_shape() {
        let data = record(&[
            (
                "a",
                record(&[("b", Value::List(vec![Value::Int(7), Value::Nil].into()))]),
            ),
            ("text", Value::Str("x".into())),
            ("x.y", Value::Int(3)),
        ]);
        let get = |path: Value| call_builtin("get", vec![data.clone(), path]).unwrap();
        let get_or = |path: &str| {
            call_builtin(
                "get",
                vec![data.clone(), Value::Str(path.into()), Value::Int(-1)],
            )
            .unwrap()
        };
        assert_eq!(get(Value::Str("a.b.0".into())), Value::Int(7));
        assert_eq!(get_or("a.b.1"), Value::Int(-1), "nil gives the default");
        assert_eq!(get_or("a.b.5"), Value::Int(-1), "past the end");
        assert_eq!(get_or("text.z"), Value::Int(-1), "a field of text");
        assert_eq!(get_or("missing"), Value::Int(-1));
        assert_eq!(get(Value::Str("missing".into())), Value::Nil);
        let dotted = Value::List(vec![Value::Str("x.y".into())].into());
        assert_eq!(get(dotted), Value::Int(3));
        // R sends positions as Floats.
        let from_r = Value::List(
            vec![
                Value::Str("a".into()),
                Value::Str("b".into()),
                Value::Float(0.0),
            ]
            .into(),
        );
        assert_eq!(get(from_r), Value::Int(7));
        let half = Value::List(vec![Value::Str("a".into()), Value::Float(0.5)].into());
        assert!(call_builtin("get", vec![data.clone(), half]).is_err());
        assert!(call_builtin("get", vec![data.clone(), Value::Float(1.0)]).is_err());
    }

    #[test]
    fn pluck_reads_the_path_from_every_item() {
        let items = Value::List(
            vec![
                record(&[("id", Value::Int(1))]),
                Value::Str("not a record".into()),
                record(&[("id", Value::Int(3))]),
            ]
            .into(),
        );
        let out =
            call_builtin("pluck", vec![items, Value::Str("id".into()), Value::Int(0)]).unwrap();
        assert_eq!(
            out,
            Value::List(vec![Value::Int(1), Value::Int(0), Value::Int(3)].into())
        );
        assert!(call_builtin("pluck", vec![Value::Int(1), Value::Str("id".into())]).is_err());
    }
}
